//! A stored graphic as it is read: its chart in Super's form, or in the form documents held before (an object with a `type`
//! key), which is mapped onto a [`Chart`]. Every reader of a graphic reads JSON (the stored form and the document wire), so the
//! chart is read as a JSON value first and its form told by its keys.

use std::sync::Arc;

use serde::Deserialize;
use serde::de::{self, Deserializer};
use serde_json::Value;

use super::model::{Chart, Extra, Grouping, Kind, Labels, Legend, Markers, Series};
use crate::graphic::{Embedded, Graphic, GraphicItem, GraphicKind};
use crate::smart_art::SmartArtSpec;

/// The longest look text the old form read, bytes: a longer one was dropped whole.
const OLD_LOOK_MAX: usize = 16 * 1024;

/// EasyWriter: the look keys 1.5.0 drew that a [`Chart`] has no field for.
const UNDRAWN: [&str; 8] = [
    "colors",
    "area",
    "plot",
    "sers",
    "text",
    "labelPos",
    "titleOverlay",
    "legendOverlay",
];

/// EasyWriter: what the name of the [`Extra`] that keeps such a look starts with. The look's own text follows.
const KEPT_LOOK: &str = "easywriter.look:";

/// [`Graphic`]'s fields with its own serde settings, its chart in either form.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StoredGraphic {
    kind: GraphicKind,
    #[serde(default)]
    items: Vec<GraphicItem>,
    #[serde(default)]
    w: f32,
    #[serde(default)]
    h: f32,
    #[serde(default)]
    source: Option<Arc<Embedded>>,
    #[serde(default)]
    smart_art: Option<Arc<SmartArtSpec>>,
    #[serde(default)]
    chart: Option<StoredChart>,
}

/// A stored chart: the old form when it has a `type` key, which [`Chart`] has none of, else Super's.
pub(crate) enum StoredChart {
    Old(OldChart),
    New(Chart),
}

impl<'de> Deserialize<'de> for StoredChart {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<StoredChart, D::Error> {
        let value = Value::deserialize(d)?;
        if value.as_object().is_some_and(|m| m.contains_key("type")) {
            serde_json::from_value(value)
                .map(StoredChart::Old)
                .map_err(de::Error::custom)
        } else {
            serde_json::from_value(value)
                .map(StoredChart::New)
                .map_err(de::Error::custom)
        }
    }
}

/// The old form, `ChartSpec`'s, as documents stored a chart before it was Super's model.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OldChart {
    #[serde(rename = "type")]
    kind: OldType,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    series: Vec<OldSeries>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    legend: Option<OldLegend>,
    #[serde(default)]
    data_labels: bool,
    #[serde(default)]
    look: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OldSeries {
    name: String,
    #[serde(default)]
    values: Vec<Option<f64>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum OldType {
    Column,
    ColumnStacked,
    Bar,
    BarStacked,
    Line,
    Area,
    Pie,
    Doughnut,
    Scatter,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum OldLegend {
    Right,
    Left,
    Top,
    Bottom,
}

impl OldType {
    /// The kind of the chart part the old writer wrote for it; its line series' markers were "none".
    fn kind(self) -> Kind {
        match self {
            OldType::Column => Kind::Column(Grouping::Standard),
            OldType::ColumnStacked => Kind::Column(Grouping::Stacked),
            OldType::Bar => Kind::Bar(Grouping::Standard),
            OldType::BarStacked => Kind::Bar(Grouping::Stacked),
            OldType::Line => Kind::Line(Markers::Hidden),
            OldType::Area => Kind::Area(Grouping::Standard),
            OldType::Pie => Kind::Pie,
            OldType::Doughnut => Kind::Doughnut,
            OldType::Scatter => Kind::Scatter,
        }
    }
}

impl OldChart {
    /// The Super chart it was: its table, title, legend and labels, and from its look the axis titles, the axes shown and the
    /// major gridlines; a look with any other key EasyWriter drew is kept whole in `extras`, which nothing draws, so that saving
    /// the document does not lose it. Sanitized, which gives a scatter its x values from its categories.
    fn into_chart(self) -> Chart {
        let mut chart = Chart {
            kind: self.kind.kind(),
            series: self
                .series
                .into_iter()
                .map(|s| Series {
                    name: s.name,
                    values: s.values,
                    x_values: None,
                    color: None,
                })
                .collect(),
            categories: self.categories,
            title: self.title,
            description: None,
            legend: match self.legend {
                None => Legend::Hidden,
                Some(OldLegend::Right) => Legend::Right,
                Some(OldLegend::Left) => Legend::Left,
                Some(OldLegend::Top) => Legend::Top,
                Some(OldLegend::Bottom) => Legend::Bottom,
            },
            labels: if self.data_labels {
                Labels::Values
            } else {
                Labels::Hidden
            },
            ..Chart::default()
        };
        if self.look.len() <= OLD_LOOK_MAX
            && let Ok(Value::Object(look)) = super::read_value(&self.look)
        {
            let on = |key: &str| look.get(key) == Some(&Value::Bool(true));
            let text = |key: &str| look.get(key).and_then(Value::as_str).map(str::to_owned);
            if let Some(t) = text("catTitle") {
                chart.axes.category.title = Some(t);
            }
            if let Some(t) = text("valTitle") {
                chart.axes.value.title = Some(t);
            }
            if on("noCatAxis") {
                chart.axes.category.shown = false;
            }
            if on("noValAxis") {
                chart.axes.value.shown = false;
            }
            if on("catGrid") {
                chart.gridlines.category.major = true;
            }
            if on("noValGrid") {
                chart.gridlines.value.major = false;
            }
            if UNDRAWN.iter().any(|key| look.contains_key(*key)) {
                chart.extras.push(Extra {
                    name: format!("{KEPT_LOOK}{}", self.look),
                });
            }
        }
        chart.sanitize();
        chart
    }
}

impl From<StoredGraphic> for Graphic {
    /// A Super chart is kept as it was read; an old one is mapped. A graphic with a chart holds no items, size or source.
    fn from(g: StoredGraphic) -> Graphic {
        let chart = match g.chart {
            None => None,
            Some(StoredChart::New(chart)) => Some(chart),
            Some(StoredChart::Old(old)) => Some(old.into_chart()),
        };
        match chart {
            Some(chart) => Graphic {
                kind: g.kind,
                smart_art: g.smart_art,
                ..Graphic::of_chart(chart)
            },
            None => Graphic {
                kind: g.kind,
                items: g.items,
                w: g.w,
                h: g.h,
                source: g.source,
                smart_art: g.smart_art,
                chart: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::chart::{Axis, Grid};

    fn read(graphic: Value) -> Result<Graphic, serde_json::Error> {
        serde_json::from_value(graphic)
    }

    fn old(chart: Value) -> Chart {
        let graphic = read(json!({"kind": "chart", "chart": chart})).expect("an old chart reads");
        graphic.chart.as_deref().cloned().expect("a chart")
    }

    fn column(look: &str) -> Value {
        json!({
            "type": "column",
            "categories": ["Q1", "Q2"],
            "series": [{"name": "Rain", "values": [1.5, null]}],
            "title": "Totals",
            "legend": "bottom",
            "dataLabels": true,
            "look": look,
        })
    }

    #[test]
    fn each_old_type_is_the_kind_its_chart_part_was() {
        let kinds = [
            ("column", Kind::Column(Grouping::Standard)),
            ("columnStacked", Kind::Column(Grouping::Stacked)),
            ("bar", Kind::Bar(Grouping::Standard)),
            ("barStacked", Kind::Bar(Grouping::Stacked)),
            ("line", Kind::Line(Markers::Hidden)),
            ("area", Kind::Area(Grouping::Standard)),
            ("pie", Kind::Pie),
            ("doughnut", Kind::Doughnut),
            ("scatter", Kind::Scatter),
        ];
        for (id, kind) in kinds {
            assert_eq!(
                old(json!({"type": id, "series": [{"name": "S"}]})).kind,
                kind,
                "{id}"
            );
        }
    }

    #[test]
    fn an_old_chart_keeps_its_table_title_legend_and_labels() {
        let chart = old(column(""));
        assert_eq!(chart.categories, ["Q1", "Q2"]);
        assert_eq!(
            chart.series,
            vec![Series {
                name: "Rain".to_string(),
                values: vec![Some(1.5), None],
                x_values: None,
                color: None,
            }]
        );
        assert_eq!(chart.title.as_deref(), Some("Totals"));
        assert_eq!(chart.description, None);
        assert_eq!(chart.legend, Legend::Bottom);
        assert_eq!(chart.labels, Labels::Values);
        let rest = Chart::default();
        assert_eq!(
            (&chart.axes, chart.gridlines, chart.palette, chart.blanks),
            (&rest.axes, rest.gridlines, rest.palette, rest.blanks),
            "an empty look keeps the model's defaults"
        );
        let plain = old(json!({"type": "column", "dataLabels": false}));
        assert_eq!(plain.labels, Labels::Hidden);
    }

    #[test]
    fn no_old_legend_is_a_hidden_legend() {
        assert_eq!(
            old(json!({"type": "pie", "legend": null})).legend,
            Legend::Hidden
        );
        assert_eq!(old(json!({"type": "pie"})).legend, Legend::Hidden);
        for (id, side) in [
            ("right", Legend::Right),
            ("left", Legend::Left),
            ("top", Legend::Top),
        ] {
            assert_eq!(old(json!({"type": "pie", "legend": id})).legend, side);
        }
    }

    #[test]
    fn the_look_gives_the_axis_titles_axes_and_major_gridlines_and_keeps_the_rest_undrawn() {
        let look = r#"{"catTitle":"Months","valTitle":"Rain","noCatAxis":true,"noValAxis":true,"catGrid":true,"noValGrid":true,"colors":["accent2"],"labelPos":"ctr","titleOverlay":true}"#;
        let chart = old(column(look));
        assert_eq!(
            chart.axes.category,
            Axis {
                title: Some("Months".to_string()),
                shown: false,
                ..Axis::default()
            }
        );
        assert_eq!(
            chart.axes.value,
            Axis {
                title: Some("Rain".to_string()),
                shown: false,
                ..Axis::default()
            }
        );
        assert_eq!(
            chart.gridlines.category,
            Grid {
                major: true,
                minor: false
            }
        );
        assert_eq!(
            chart.gridlines.value,
            Grid {
                major: false,
                minor: false
            }
        );
        let rest = Chart::default();
        assert_eq!(chart.palette, rest.palette, "colours are not drawn");
        assert_eq!(
            chart.extras,
            vec![Extra {
                name: format!("easywriter.look:{look}"),
            }],
            "colours and the rest are kept with the look they were in"
        );
        let saved = serde_json::to_value(&chart).expect("saves");
        let again = read(json!({"kind": "chart", "chart": saved})).expect("reads");
        assert_eq!(again.chart.as_deref(), Some(&chart), "and once saved");
        assert!(
            old(column(r#"{"catTitle":"Months","noValGrid":true}"#))
                .extras
                .is_empty(),
            "a look the model holds leaves nothing over"
        );

        let off = old(column(
            r#"{"noCatAxis":false,"catGrid":"yes","noValGrid":1,"catTitle":5}"#,
        ));
        assert_eq!(off.axes, rest.axes, "only true turns a key on");
        assert_eq!(off.gridlines, rest.gridlines);

        for bad in ["not json", "[1, 2]", "\"text\""] {
            let chart = old(column(bad));
            assert_eq!(
                (&chart.axes, chart.gridlines),
                (&rest.axes, rest.gridlines),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_look_over_16_kb_is_dropped_whole() {
        let big = format!(
            r#"{{"catTitle":"Months","pad":"{}"}}"#,
            "x".repeat(16 * 1024)
        );
        assert!(big.len() > 16 * 1024);
        assert_eq!(old(column(&big)).axes.category.title, None);
        let fits = format!(
            r#"{{"catTitle":"Months","pad":"{}"}}"#,
            "x".repeat(16 * 1024 - 40)
        );
        assert!(fits.len() <= 16 * 1024);
        assert_eq!(
            old(column(&fits)).axes.category.title.as_deref(),
            Some("Months")
        );
    }

    #[test]
    fn an_old_scatter_keeps_its_categories_and_takes_them_as_its_x_values() {
        let chart = old(json!({
            "type": "scatter",
            "categories": ["1", "2", "3", "4"],
            "series": [{"name": "Series 1", "values": [2.1, 3.4, 3.0, 4.6]}, {"name": "Series 2", "values": [1.2, 1.9, 2.8, 3.1]}],
            "legend": "bottom",
        }));
        assert_eq!(chart.categories, ["1", "2", "3", "4"]);
        let x = Some(vec![Some(1.0), Some(2.0), Some(3.0), Some(4.0)]);
        assert!(chart.series.iter().all(|s| s.x_values == x), "{chart:?}");
        assert_eq!(chart.series[1].values[3], Some(3.1));
    }

    #[test]
    fn an_old_chart_with_an_unknown_type_does_not_read() {
        for chart in [
            json!({"type": "bogus"}),
            json!({"type": null}),
            json!({"type": "column", "legend": "middle"}),
            json!({"type": "column", "series": [{"values": [1]}]}),
        ] {
            assert!(
                read(json!({"kind": "chart", "chart": chart})).is_err(),
                "{chart}"
            );
        }
    }

    #[test]
    fn a_super_chart_is_read_as_it_is() {
        let stored = json!({
            "kind": {"column": "standard"},
            "series": [{"name": "A", "values": [1.0], "xValues": [5.0], "color": 7}],
            "title": "  T  ",
        });
        let graphic = read(json!({"kind": "chart", "chart": stored})).expect("reads");
        let chart = graphic.chart.as_deref().expect("a chart");
        assert_eq!(chart.title.as_deref(), Some("  T  "), "not sanitized");
        assert_eq!(chart.series[0].x_values, Some(vec![Some(5.0)]));
        assert_eq!(chart.series[0].color, Some(7));
        assert!(read(json!({"kind": "chart", "chart": {"kind": "bogus"}})).is_err());
    }

    #[test]
    fn a_graphic_with_a_chart_of_either_form_holds_no_items_size_or_source() {
        let item = json!({"type": "image", "rect": [0, 0, 1, 1], "media": "m.png"});
        let source = json!({"xml": "<a:graphic/>", "refs": []});
        for chart in [column(""), json!({"kind": "pie"})] {
            let g = read(json!({
                "kind": "chart", "items": [item], "w": 10.0, "h": 5.0, "source": source, "chart": chart,
            }))
            .expect("reads");
            assert!(g.chart.is_some());
            assert!(g.items.is_empty() && g.w == 0.0 && g.h == 0.0 && g.source.is_none());
        }
        let word =
            read(json!({"kind": "chart", "items": [item], "w": 10.0, "h": 5.0, "source": source}))
                .expect("reads");
        assert_eq!(
            (word.items.len(), word.w, word.h, word.source.is_some()),
            (1, 10.0, 5.0, true),
            "a graphic with no chart keeps what it holds"
        );
    }
}
