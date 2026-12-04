//! Each boilerplate is a kind Excel has, with the type COM reports and the plot element Excel writes (test/fixtures/sheets/
//! excel-charts-core.json, from scripts/sheets/probe-charts.ps1).

use serde_json::Value;
use ew_chart::Kind;

const FIXTURE: &str = include_str!("../../../../../test/fixtures/sheets/excel-charts-core.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE.trim_start_matches('\u{feff}')).expect("the probe's JSON")
}

/// The probe's case id of a kind (its order is `Kind::ALL`'s).
fn case(kind: Kind) -> Value {
    let i = Kind::ALL
        .iter()
        .position(|k| *k == kind)
        .expect("a boilerplate");
    fixture()["kinds"][i].clone()
}

fn text(v: &Value) -> Option<&str> {
    v.as_str()
}

#[test]
fn the_probe_ran_without_touching_the_clipboard() {
    assert_eq!(
        fixture()["clipboardSequenceChanged"],
        Value::Bool(false),
        "clipboard"
    );
    assert_eq!(
        fixture()["kinds"].as_array().map(Vec::len),
        Some(Kind::ALL.len()),
        "one case a kind"
    );
}

#[test]
fn each_kind_is_the_chart_type_excel_reports() {
    for kind in Kind::ALL {
        let c = case(kind);
        assert_eq!(
            c["com"]["chartType"].as_i64(),
            Some(i64::from(kind.excel_chart_type())),
            "{} ({})",
            kind.name(),
            c["id"]
        );
    }
}

#[test]
fn each_kind_is_the_plot_element_excel_writes() {
    for kind in Kind::ALL {
        let c = case(kind);
        let xml = &c["xml"];
        let plot = kind.excel_plot();
        let id = &c["id"];
        assert_eq!(text(&xml["element"]), Some(plot.element), "element of {id}");
        assert_eq!(text(&xml["barDir"]), plot.bar_dir, "barDir of {id}");
        assert_eq!(text(&xml["grouping"]), plot.grouping, "grouping of {id}");
        assert_eq!(
            text(&xml["varyColors"]),
            Some(if plot.vary_colors { "1" } else { "0" }),
            "varyColors of {id}"
        );
        let style = text(&xml["scatterStyle"]).or(text(&xml["radarStyle"]));
        assert_eq!(style, plot.style, "style of {id}");
        assert_eq!(
            text(&xml["marker"]).map(|m| m == "1"),
            plot.marker,
            "marker of {id}"
        );
    }
}

#[test]
fn a_new_excel_chart_has_a_legend_at_the_bottom_and_is_five_by_three_inches() {
    // The model's default legend is Excel's; the pictures are drawn at Excel's default size.
    assert_eq!(ew_chart::Legend::default(), ew_chart::Legend::Bottom);
    for kind in Kind::ALL {
        let c = case(kind);
        assert_eq!(c["com"]["width"].as_f64(), Some(360.0), "{}", c["id"]);
        assert_eq!(c["com"]["height"].as_f64(), Some(216.0), "{}", c["id"]);
        if kind != Kind::Radar {
            assert_eq!(text(&c["xml"]["legendPos"]), Some("b"), "{}", c["id"]);
        }
    }
}
