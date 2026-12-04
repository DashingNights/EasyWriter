//! The model: what Excel can hold, and a chart through JSON.

use ew_chart::{Beyond, Chart, Extra, Grouping, Kind};

#[test]
fn every_boilerplate_is_one_excel_can_hold() {
    for kind in Kind::ALL {
        let mut chart = Chart::sample(kind);
        chart.axes.value.title = Some("Visitors".to_string());
        chart.labels = ew_chart::Labels::Values;
        assert_eq!(chart.excel_can_hold(), Ok(()), "{}", kind.name());
    }
}

#[test]
fn a_chart_with_a_setting_beyond_excel_names_each_one() {
    let mut chart = Chart::sample(Kind::Line(ew_chart::Markers::Shown));
    chart.extras = vec![
        Extra {
            name: "Gradient fill".to_string(),
        },
        Extra {
            name: "Annotations".to_string(),
        },
    ];
    let beyond = chart
        .excel_can_hold()
        .expect_err("two extras are beyond Excel");
    assert_eq!(
        beyond,
        vec![
            Beyond::Extra {
                name: "Gradient fill".to_string()
            },
            Beyond::Extra {
                name: "Annotations".to_string()
            }
        ]
    );
    assert_eq!(beyond[0].to_string(), "Gradient fill");
}

#[test]
fn a_chart_goes_through_json_and_back_and_old_json_reads_with_defaults() {
    let chart = Chart::sample(Kind::Bar(Grouping::Percent));
    let json = serde_json::to_string(&chart).expect("a chart writes");
    let back: Chart = serde_json::from_str(&json).expect("and reads");
    assert_eq!(back, chart);
    // A chart written before a field existed reads with that field's default.
    let old: Chart =
        serde_json::from_str(r#"{"kind":"pie","series":[{"name":"A","values":[1.0,null]}]}"#)
            .expect("old JSON");
    assert_eq!(old.kind, Kind::Pie);
    assert_eq!(old.series[0].values, vec![Some(1.0), None]);
    assert_eq!(old.legend, ew_chart::Legend::Bottom);
    assert!(old.extras.is_empty(), "no extras");
}

#[test]
fn there_are_fifteen_boilerplates_and_each_is_named_once() {
    let mut names: Vec<&str> = Kind::ALL.iter().map(|k| k.name()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 15, "names");
    assert_eq!(
        Kind::default(),
        Kind::Column(Grouping::Standard),
        "Excel's default chart"
    );
}

#[test]
fn each_kind_has_an_id_a_command_names_it_by() {
    let mut ids: Vec<&str> = Kind::ALL.iter().map(|k| k.id()).collect();
    for kind in Kind::ALL {
        assert_eq!(Kind::from_id(kind.id()), Some(kind), "{}", kind.name());
    }
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 15, "ids");
    assert_eq!(Kind::from_id("column"), Some(Kind::default()));
    assert_eq!(Kind::from_id("Column"), None, "ids are exact");
    assert_eq!(Kind::from_id("bubble"), None, "no boilerplate");
}
