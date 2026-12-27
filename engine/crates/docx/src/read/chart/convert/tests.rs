//! `word_chart` on chart parts built here in the shape Word writes them (ECMA-376 Part 1 §21.2; the reader's own tests build
//! theirs the same way, read/chart/tests.rs): the repository holds no Word file with a chart. Every expected value is the part's.

use std::sync::Arc;

use super::*;
use crate::package::EmbeddedPart;
use ew_doc::chart::{Grouping, Markers, kept_kind_name};
use ew_doc::graphic::EmbeddedRef;

const NS: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
/// A category axis (id 1) and a value axis (id 2) with its major gridlines, linked to the source.
const AXES: &str = r#"<c:catAx><c:axId val="1"/><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:crossAx val="1"/></c:valAx>"#;
/// A scatter's horizontal (id 1) and vertical (id 2) value axes.
const XY_AXES: &str = r#"<c:valAx><c:axId val="1"/><c:axPos val="b"/><c:crossAx val="2"/></c:valAx><c:valAx><c:axId val="2"/><c:axPos val="l"/><c:majorGridlines/><c:crossAx val="1"/></c:valAx>"#;
const CHART_PART: &str = "word/charts/chart1.xml";

/// A chart part: `before` ahead of `c:chart` (`c:date1904`), `plot` in its plot area and `after` behind it (`c:externalData`).
fn part_with(before: &str, plot: &str, after: &str) -> String {
    format!(
        r#"<c:chartSpace {NS}>{before}<c:chart><c:autoTitleDeleted val="1"/><c:plotArea>{plot}</c:plotArea><c:legend><c:legendPos val="b"/></c:legend></c:chart>{after}</c:chartSpace>"#
    )
}

fn part(plot: &str) -> String {
    part_with("", plot, "")
}

fn converted(xml: &str) -> WordChart {
    chart_of_part(&xml::parse(xml.as_bytes()).expect("a chart part"), None)
}

fn converts(xml: &str) -> (Chart, Vec<String>) {
    match converted(xml) {
        WordChart::Converts { chart, left_out } => (chart, left_out),
        other => panic!("stays: {other:?}"),
    }
}

/// The points of a cache or literal, a "" left out (a blank).
fn pts(points: &[&str]) -> String {
    points
        .iter()
        .enumerate()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!(r#"<c:pt idx="{k}"><c:v>{v}</c:v></c:pt>"#))
        .collect()
}

fn num_cache(code: &str, values: &[&str]) -> String {
    format!(
        r#"<c:numRef><c:f>Sheet1!$B$2:$B$9</c:f><c:numCache><c:formatCode>{code}</c:formatCode><c:ptCount val="{}"/>{}</c:numCache></c:numRef>"#,
        values.len(),
        pts(values)
    )
}

fn str_cache(texts: &[&str]) -> String {
    format!(
        r#"<c:strRef><c:f>Sheet1!$A$2:$A$9</c:f><c:strCache><c:ptCount val="{}"/>{}</c:strCache></c:strRef>"#,
        texts.len(),
        pts(texts)
    )
}

fn name(order: usize, name: &str) -> String {
    format!(
        r#"<c:idx val="{order}"/><c:order val="{order}"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{name}</c:v></c:pt></c:strCache></c:strRef></c:tx>"#
    )
}

/// A bar, line or area series: its categories as text, its values in `code`, and `extra` at its end (`c:trendline`).
fn ser(
    order: usize,
    title: &str,
    cats: &[&str],
    values: &[&str],
    code: &str,
    extra: &str,
) -> String {
    format!(
        "<c:ser>{}<c:cat>{}</c:cat><c:val>{}</c:val>{extra}</c:ser>",
        name(order, title),
        str_cache(cats),
        num_cache(code, values)
    )
}

/// A scatter series with markers only (`a:ln` with `a:noFill`): its x values in `x_code` (none when `xs` is empty) and its y.
fn xy(order: usize, title: &str, xs: &[&str], x_code: &str, ys: &[&str]) -> String {
    let x = if xs.is_empty() {
        String::new()
    } else {
        format!("<c:xVal>{}</c:xVal>", num_cache(x_code, xs))
    };
    format!(
        r#"<c:ser>{}<c:spPr><a:ln w="25400"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="circle"/></c:marker>{x}<c:yVal>{}</c:yVal></c:ser>"#,
        name(order, title),
        num_cache("General", ys)
    )
}

fn bar(grouping: &str, sers: &str) -> String {
    format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="{grouping}"/><c:varyColors val="0"/>{sers}<c:axId val="1"/><c:axId val="2"/></c:barChart>"#
    )
}

fn scatter(sers: &str) -> String {
    format!(
        r#"<c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>{sers}<c:axId val="1"/><c:axId val="2"/></c:scatterChart>{XY_AXES}"#
    )
}

fn desktop_and_mobile() -> String {
    [
        ser(
            0,
            "Desktop",
            &["Jan", "Feb"],
            &["186", "305"],
            "General",
            "",
        ),
        ser(1, "Mobile", &["Jan", "Feb"], &["80", "200"], "General", ""),
    ]
    .concat()
}

fn values(chart: &Chart) -> Vec<(&str, Vec<Option<f64>>)> {
    chart
        .series
        .iter()
        .map(|s| (s.name.as_str(), s.values.clone()))
        .collect()
}

#[test]
fn a_cached_part_converts_with_its_categories_series_and_legend() {
    let (chart, left_out) = converts(&part(&format!(
        "{}{AXES}",
        bar("clustered", &desktop_and_mobile())
    )));
    assert_eq!(chart.kind, Kind::Column(Grouping::Standard));
    assert_eq!(chart.categories, ["Jan", "Feb"]);
    assert_eq!(
        values(&chart),
        [
            ("Desktop", vec![Some(186.0), Some(305.0)]),
            ("Mobile", vec![Some(80.0), Some(200.0)])
        ]
    );
    assert!(
        chart
            .series
            .iter()
            .all(|s| s.x_values.is_none() && s.color.is_none()),
        "no x values, the palette's colours"
    );
    assert_eq!(chart.title, None, "the automatic title is deleted");
    assert_eq!(chart.legend, Legend::Bottom);
    assert_eq!(chart.labels, Labels::Hidden);
    assert_eq!(chart.gridlines, Gridlines::default());
    assert!(
        chart.axes.category.shown && chart.axes.value.shown,
        "{:?}",
        chart.axes
    );
    assert!(left_out.is_empty(), "{left_out:?}");
}

#[test]
fn a_literal_part_converts_with_the_literals() {
    let lit = r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Visits</c:v></c:tx><c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>Mon</c:v></c:pt><c:pt idx="1"><c:v>Tue</c:v></c:pt></c:strLit></c:cat><c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>4.5</c:v></c:pt></c:numLit></c:val></c:ser>"#;
    let (chart, _) = converts(&part(&format!("{}{AXES}", bar("clustered", lit))));
    assert_eq!(chart.categories, ["Mon", "Tue"]);
    assert_eq!(values(&chart), [("Visits", vec![Some(3.0), Some(4.5)])]);
}

#[test]
fn a_3d_part_converts_flat_with_its_look_left_out() {
    let plot = format!(
        r#"<c:bar3DChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>{}<c:shape val="box"/><c:axId val="1"/><c:axId val="2"/><c:axId val="0"/></c:bar3DChart>{AXES}"#,
        desktop_and_mobile()
    );
    let (chart, left_out) = converts(&part_with("", &plot, ""));
    assert_eq!(chart.kind, Kind::Column(Grouping::Standard));
    assert_eq!(left_out, ["3-D look"]);
}

#[test]
fn a_bubble_stays_a_word_chart() {
    let plot = r#"<c:bubbleChart><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:xVal><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:xVal><c:yVal><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>2</c:v></c:pt></c:numLit></c:yVal><c:bubbleSize><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>3</c:v></c:pt></c:numLit></c:bubbleSize></c:ser><c:axId val="1"/><c:axId val="2"/></c:bubbleChart>"#;
    assert_eq!(
        converted(&part(&format!("{plot}{XY_AXES}"))),
        WordChart::Stays {
            kind: "bubbleChart".to_string(),
            why: Stays::Kind
        }
    );
}

#[test]
fn a_combo_of_two_kinds_stays() {
    let line = format!(
        r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart>"#,
        ser(2, "Tablet", &["Jan", "Feb"], &["10", "20"], "General", "")
    );
    let stays = converted(&part(&format!(
        "{}{line}{AXES}",
        bar("clustered", &desktop_and_mobile())
    )));
    assert_eq!(
        stays,
        WordChart::Stays {
            kind: "barChart+lineChart".to_string(),
            why: Stays::Combo
        }
    );
    assert!(
        matches!(&stays, WordChart::Stays { kind, .. } if kept_kind_name(kind) == "Combo"),
        "{stays:?}"
    );
}

#[test]
fn two_plots_of_one_kind_join_on_one_pair_of_axes_and_stay_on_two() {
    // The second plot comes first in the file and holds the series of order 0.
    let first = bar(
        "clustered",
        &ser(1, "Mobile", &["Jan", "Feb"], &["80", "200"], "General", ""),
    );
    let second = |ids: [u8; 2]| {
        format!(
            r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}<c:axId val="{}"/><c:axId val="{}"/></c:barChart>"#,
            ser(
                0,
                "Desktop",
                &["Jan", "Feb"],
                &["186", "305"],
                "General",
                ""
            ),
            ids[0],
            ids[1]
        )
    };
    let more = r#"<c:catAx><c:axId val="3"/><c:delete val="1"/><c:axPos val="b"/><c:crossAx val="4"/></c:catAx><c:valAx><c:axId val="4"/><c:axPos val="r"/><c:crossAx val="3"/></c:valAx>"#;
    assert_eq!(
        converted(&part(&format!("{}{first}{AXES}{more}", second([3, 4])))),
        stays("barChart", Stays::SecondAxis)
    );
    let (chart, left_out) = converts(&part(&format!("{}{first}{AXES}", second([1, 2]))));
    assert_eq!(chart.kind, Kind::Column(Grouping::Standard));
    assert_eq!(
        values(&chart),
        [
            ("Desktop", vec![Some(186.0), Some(305.0)]),
            ("Mobile", vec![Some(80.0), Some(200.0)])
        ]
    );
    assert!(left_out.is_empty(), "{left_out:?}");
}

#[test]
fn a_column_chart_with_a_second_value_axis_stays() {
    let plot = bar("clustered", &desktop_and_mobile());
    let second = r#"<c:valAx><c:axId val="4"/><c:axPos val="r"/><c:crossAx val="1"/></c:valAx>"#;
    assert_eq!(
        converted(&part(&format!("{plot}{AXES}{second}"))),
        stays("barChart", Stays::SecondAxis)
    );
}

#[test]
fn a_percent_part_keeps_the_files_values_and_its_linked_axis() {
    // Word links a 100 % chart's value axis to "0%"; the cache's own code is "0.0".
    let sers = [
        ser(0, "A", &["Q1", "Q2"], &["1", "3"], "0.0", ""),
        ser(1, "B", &["Q1", "Q2"], &["3", "1"], "0.0", ""),
    ]
    .concat();
    let axes = r#"<c:catAx><c:axId val="1"/><c:axPos val="b"/></c:catAx><c:valAx><c:axId val="2"/><c:axPos val="l"/><c:numFmt formatCode="0%" sourceLinked="1"/></c:valAx>"#;
    let (chart, _) = converts(&part(&format!("{}{axes}", bar("percentStacked", &sers))));
    assert_eq!(chart.kind, Kind::Column(Grouping::Percent));
    assert_eq!(
        values(&chart),
        [
            ("A", vec![Some(1.0), Some(3.0)]),
            ("B", vec![Some(3.0), Some(1.0)])
        ]
    );
    assert_eq!(chart.axes.value.format, None, "linked");
    assert_eq!(chart.axes.value.source_format.as_deref(), Some("0.0"));
}

#[test]
fn an_axis_with_its_own_code_keeps_it_as_its_format() {
    let axes = r##"<c:catAx><c:axId val="1"/><c:axPos val="b"/></c:catAx><c:valAx><c:axId val="2"/><c:axPos val="l"/><c:numFmt formatCode="#,##0.00" sourceLinked="0"/></c:valAx>"##;
    let (chart, _) = converts(&part(&format!(
        "{}{axes}",
        bar("clustered", &desktop_and_mobile())
    )));
    assert_eq!(chart.axes.value.format.as_deref(), Some("#,##0.00"));
    assert_eq!(chart.axes.value.source_format, None, "General is none");
}

#[test]
fn a_scatter_converts_with_its_x_values_and_no_categories() {
    let (chart, left_out) = converts(&part(&scatter(&xy(
        0,
        "Mobile",
        &["1.5", "2.5", "4"],
        "0.0",
        &["10", "20", "30"],
    ))));
    assert_eq!(chart.kind, Kind::Scatter);
    assert!(chart.categories.is_empty(), "{:?}", chart.categories);
    assert_eq!(
        chart.series[0].x_values,
        Some(vec![Some(1.5), Some(2.5), Some(4.0)])
    );
    assert_eq!(
        chart.series[0].values,
        vec![Some(10.0), Some(20.0), Some(30.0)]
    );
    assert_eq!(chart.axes.category.source_format.as_deref(), Some("0.0"));
    assert!(left_out.is_empty(), "{left_out:?}");
}

#[test]
fn a_scatters_series_keep_their_own_x_values_and_nothing_is_left_out() {
    // B has no x values in the file: it is drawn at 1, 2, 3.
    let sers = [
        xy(0, "A", &["5", "6", "7"], "General", &["1", "2", "3"]),
        xy(1, "B", &[], "General", &["4", "5", "6"]),
    ]
    .concat();
    let (chart, left_out) = converts(&part(&scatter(&sers)));
    assert_eq!(
        chart.series[1].x_values,
        Some(vec![Some(1.0), Some(2.0), Some(3.0)])
    );
    assert!(left_out.is_empty(), "{left_out:?}");
}

/// A scatter series whose `c:xVal` holds `x`, with the y values 1, 2, 3.
fn x_ser(order: usize, x: &str) -> String {
    format!(
        r#"<c:ser>{}<c:xVal>{x}</c:xVal><c:yVal>{}</c:yVal></c:ser>"#,
        name(order, "S"),
        num_cache("General", &["1", "2", "3"])
    )
}

#[test]
fn a_scatters_x_labels_that_read_as_numbers_move_no_point_and_are_left_out() {
    let one_two_three = Some(vec![Some(1.0), Some(2.0), Some(3.0)]);
    let years = str_cache(&["2019", "2020", "2035"]);
    let (chart, left_out) = converts(&part(&scatter(&x_ser(0, &years))));
    assert_eq!(chart.series[0].x_values, one_two_three);
    assert!(chart.categories.is_empty(), "{:?}", chart.categories);
    assert_eq!(left_out, ["text in the X column"]);

    // Only the first series has labels: the second keeps its numbers.
    let mixed = [
        x_ser(0, &str_cache(&["a", "b", "c"])),
        x_ser(1, &num_cache("General", &["5", "6", "7"])),
    ]
    .concat();
    let (chart, left_out) = converts(&part(&scatter(&mixed)));
    assert_eq!(chart.series[0].x_values, one_two_three);
    assert_eq!(
        chart.series[1].x_values,
        Some(vec![Some(5.0), Some(6.0), Some(7.0)])
    );
    assert_eq!(left_out, ["text in the X column"]);

    let levels = r#"<c:multiLvlStrRef><c:f>Sheet1!$A$2:$B$4</c:f><c:multiLvlStrCache><c:ptCount val="3"/><c:lvl><c:pt idx="0"><c:v>a</c:v></c:pt></c:lvl></c:multiLvlStrCache></c:multiLvlStrRef>"#;
    let (chart, left_out) = converts(&part(&scatter(&x_ser(0, levels))));
    assert_eq!(chart.series[0].x_values, one_two_three);
    assert_eq!(left_out, ["text in the X column"]);

    // A reference with no cache holds no text to leave out.
    let bare = "<c:strRef><c:f>Sheet1!$A$2:$A$4</c:f></c:strRef>";
    let (chart, left_out) = converts(&part(&scatter(&x_ser(0, bare))));
    assert_eq!(chart.series[0].x_values, one_two_three);
    assert!(left_out.is_empty(), "{left_out:?}");
}

#[test]
fn a_scatter_whose_joined_rows_pass_the_table_stays() {
    // Two series of 2,001 points on different x values join into 4,002 rows, over 4,000.
    let column =
        |from: usize| -> Vec<String> { (from..from + 2_001).map(|i| i.to_string()).collect() };
    let (a, b) = (column(0), column(10_000));
    fn refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    let sers = [
        xy(0, "A", &refs(&a), "General", &refs(&a)),
        xy(1, "B", &refs(&b), "General", &refs(&b)),
    ]
    .concat();
    assert_eq!(
        converted(&part(&scatter(&sers))),
        WordChart::Stays {
            kind: "scatterChart".to_string(),
            why: Stays::TooBig
        }
    );
}

#[test]
fn minor_gridlines_are_read_from_each_axis() {
    let axes = r#"<c:catAx><c:axId val="1"/><c:axPos val="b"/><c:minorGridlines/></c:catAx><c:valAx><c:axId val="2"/><c:axPos val="l"/><c:majorGridlines/><c:minorGridlines/></c:valAx>"#;
    let (chart, _) = converts(&part(&format!(
        "{}{axes}",
        bar("clustered", &desktop_and_mobile())
    )));
    assert_eq!(
        chart.gridlines,
        Gridlines {
            category: Grid {
                major: false,
                minor: true
            },
            value: Grid {
                major: true,
                minor: true
            },
        }
    );
}

#[test]
fn a_trendline_is_left_out() {
    let sers = ser(
        0,
        "Desktop",
        &["Jan", "Feb"],
        &["186", "305"],
        "General",
        r#"<c:trendline><c:trendlineType val="linear"/></c:trendline>"#,
    );
    let (_, left_out) = converts(&part(&format!("{}{AXES}", bar("clustered", &sers))));
    assert_eq!(left_out, ["trendline"]);
}

/// A bar series whose categories are levels deep (`c:multiLvlStrRef`): `inner` at every index (a "" is no point), then each of
/// `outer`, inner first, with its labels at the index their group starts.
fn level_ser(inner: &[&str], outer: &[&[(usize, &str)]]) -> String {
    let groups: String = outer
        .iter()
        .map(|level| {
            let labels: String = level
                .iter()
                .map(|(k, v)| format!(r#"<c:pt idx="{k}"><c:v>{v}</c:v></c:pt>"#))
                .collect();
            format!("<c:lvl>{labels}</c:lvl>")
        })
        .collect();
    let values: Vec<String> = (1..=inner.len()).map(|v| v.to_string()).collect();
    let values: Vec<&str> = values.iter().map(String::as_str).collect();
    format!(
        r#"<c:ser>{}<c:cat><c:multiLvlStrRef><c:f>Sheet1!$A$2:$B$9</c:f><c:multiLvlStrCache><c:ptCount val="{}"/><c:lvl>{}</c:lvl>{groups}</c:multiLvlStrCache></c:multiLvlStrRef></c:cat><c:val>{}</c:val></c:ser>"#,
        name(0, "Sales"),
        inner.len(),
        pts(inner),
        num_cache("General", &values)
    )
}

/// The levels joined as `categories`, the outer level listed as "category groups (...)".
#[test]
fn two_level_categories_convert_as_joined_labels_with_the_groups_left_out() {
    let sers = level_ser(&["Q1", "Q2", "Q1", "Q2"], &[&[(0, "2025"), (2, "2026")]]);
    let (chart, left_out) = converts(&part(&format!("{}{AXES}", bar("clustered", &sers))));
    assert_eq!(
        chart.categories,
        ["2025 Q1", "2025 Q2", "2026 Q1", "2026 Q2"]
    );
    assert_eq!(values(&chart)[0].1.len(), 4);
    assert_eq!(left_out, ["category groups (2025, 2026)"]);

    let years = [
        "2020", "2021", "2022", "2023", "2024", "2025", "2026", "2027",
    ];
    let outer: Vec<(usize, &str)> = years.iter().copied().enumerate().collect();
    let sers = level_ser(&["A"; 8], &[&outer]);
    let (_, left_out) = converts(&part(&format!("{}{AXES}", bar("clustered", &sers))));
    assert_eq!(
        left_out,
        ["category groups (2020, 2021, 2022, 2023, 2024 and 3 more)"]
    );
}

#[test]
fn each_rows_label_joins_every_level_that_holds_there() {
    let categories = |sers: &str| {
        converts(&part(&format!("{}{AXES}", bar("clustered", sers))))
            .0
            .categories
    };
    let three = level_ser(
        &["Jan", "Feb", "Mar", "Apr"],
        &[&[(0, "H1"), (2, "H2")], &[(0, "2025")]],
    );
    assert_eq!(
        categories(&three),
        ["2025 H1 Jan", "2025 H1 Feb", "2025 H2 Mar", "2025 H2 Apr"]
    );
    // With no count declared, the longest level gives the rows.
    let uncounted = three.replacen(r#"<c:ptCount val="4"/><c:lvl>"#, "<c:lvl>", 1);
    assert!(uncounted != three);
    assert_eq!(categories(&uncounted), categories(&three));
    // A row with no inner label keeps its outer one.
    let total = level_ser(&["Jan", "Feb", ""], &[&[(0, "2025"), (2, "Total")]]);
    assert_eq!(categories(&total), ["2025 Jan", "2025 Feb", "Total"]);
    // The joined label is cut, not each piece.
    let (outer, inner) = ("a".repeat(200), "b".repeat(100));
    let long = level_ser(&[&inner], &[&[(0, &outer)]]);
    assert_eq!(categories(&long), [format!("{outer} {}", "b".repeat(54))]);
}

#[test]
fn a_moved_series_keeps_the_colour_of_its_index() {
    let colours = |indices: [usize; 2]| {
        let sers: String = indices
            .iter()
            .enumerate()
            .map(|(order, idx)| {
                ser(order, "S", &["Jan"], &["1"], "General", "").replacen(
                    &format!(r#"<c:idx val="{order}"/>"#),
                    &format!(r#"<c:idx val="{idx}"/>"#),
                    1,
                )
            })
            .collect();
        let (chart, _) = converts(&part(&format!("{}{AXES}", bar("clustered", &sers))));
        chart.series.iter().map(|s| s.color).collect::<Vec<_>>()
    };
    assert_eq!(colours([3, 1]), [Some(3), Some(1)]);
    assert_eq!(colours([0, 1]), [None, None], "each its own place");
    assert_eq!(colours([2, 2]), [None, None], "not one each");
}

#[test]
fn a_pie_office_made_has_a_new_charts_gridlines() {
    let pie = format!(
        r#"<c:pieChart><c:varyColors val="1"/>{}</c:pieChart>"#,
        ser(0, "Desktop", &["Jan", "Feb"], &["1", "2"], "General", "")
    );
    let (chart, _) = converts(&part(&pie));
    assert_eq!(chart.kind, Kind::Pie);
    assert_eq!(chart.gridlines, Gridlines::default());
}

#[test]
fn an_office_2016_chart_stays_under_its_layouts_name() {
    let cx = r#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"><cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="waterfall"/></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"#;
    let space = xml::parse(cx.as_bytes()).expect("a chart part");
    assert_eq!(
        chart_ex_stays(Some(&space)),
        stays("waterfall", Stays::Kind)
    );
    assert_eq!(chart_ex_stays(None), stays("", Stays::NoPart));
}

/// A Super chart keeps 255 characters of text where the Word chart's drawing keeps 200 (`MAX_LABEL`).
#[test]
fn a_long_name_and_category_convert_whole_where_the_word_drawing_cuts_them() {
    let long_name = "n".repeat(230);
    let long_cat = "c".repeat(230);
    let sers = ser(
        0,
        &long_name,
        &[long_cat.as_str(), "Feb"],
        &["1", "2"],
        "General",
        "",
    );
    let xml = part(&format!("{}{AXES}", bar("clustered", &sers)));
    let (chart, _) = converts(&xml);
    assert_eq!(chart.series[0].name, long_name);
    assert_eq!(chart.categories[0], long_cat);
    let space = xml::parse(xml.as_bytes()).expect("a chart part");
    let drawn = crate::read::chart::Chart::parse(&space, &[]).expect("the Word chart");
    assert_eq!(drawn.plots[0].series[0].name.chars().count(), 200);
    assert_eq!(drawn.cats[0].chars().count(), 200);
}

#[test]
fn a_part_with_no_numbers_stays() {
    let sers = ser(0, "Desktop", &["Jan", "Feb"], &["", ""], "General", "");
    assert_eq!(
        converted(&part(&format!("{}{AXES}", bar("clustered", &sers)))),
        WordChart::Stays {
            kind: "barChart".to_string(),
            why: Stays::NoNumbers
        }
    );
}

/// "Settled after the review", numfmt-dates: a date-coded scatter keeps its serials and its code, so `Codes` writes them as
/// dates. Serials 45292 and 45323 are 1 January and 1 February 2024 in the 1900 system, and 43830 and 43861 in the 1904 one
/// (1462 days fewer): a 1904 part's x serials move into the 1900 system, and its numbers that are not dates stay.
#[test]
fn a_date_coded_scatter_keeps_its_serials_in_the_1900_system() {
    let dates = |before: &str, xs: &[&str]| {
        converts(&part_with(
            before,
            &scatter(&xy(0, "Visits", xs, "m/d/yyyy", &["5", "8"])),
            "",
        ))
        .0
    };
    let want = Some(vec![Some(45292.0), Some(45323.0)]);
    let chart = dates("", &["45292", "45323"]);
    assert_eq!(chart.series[0].x_values, want);
    assert_eq!(
        chart.axes.category.source_format.as_deref(),
        Some("m/d/yyyy")
    );
    let chart = dates(r#"<c:date1904 val="1"/>"#, &["43830", "43861"]);
    assert_eq!(chart.series[0].x_values, want, "moved by 1462 days");
    let (plain, _) = converts(&part_with(
        r#"<c:date1904 val="1"/>"#,
        &scatter(&xy(0, "Visits", &["1", "2"], "General", &["5", "8"])),
        "",
    ));
    assert_eq!(
        plain.series[0].x_values,
        Some(vec![Some(1.0), Some(2.0)]),
        "not dates"
    );
    // The horizontal axis's own code decides, as the Word reader writes its labels in it before the cache's.
    let axis_coded = |x_code: &str, axis_code: &str| {
        let plot = scatter(&xy(0, "Visits", &["43830", "43861"], x_code, &["5", "8"])).replacen(
            r#"<c:axPos val="b"/>"#,
            &format!(r#"<c:axPos val="b"/><c:numFmt formatCode="{axis_code}" sourceLinked="0"/>"#),
            1,
        );
        converts(&part_with(r#"<c:date1904 val="1"/>"#, &plot, "")).0
    };
    let chart = axis_coded("General", "m/d/yyyy");
    assert_eq!(chart.axes.category.format.as_deref(), Some("m/d/yyyy"));
    assert_eq!(chart.series[0].x_values, want, "the axis writes dates");
    let chart = axis_coded("m/d/yyyy", "0.0");
    assert_eq!(
        chart.series[0].x_values,
        Some(vec![Some(43830.0), Some(43861.0)]),
        "the axis writes numbers"
    );
}

#[test]
fn a_part_past_255_series_stays_though_the_reader_keeps_256() {
    let sers: String = (0..256)
        .map(|i| ser(i, &format!("S{i}"), &["Jan"], &["1"], "General", ""))
        .collect();
    let xml = part(&format!("{}{AXES}", bar("clustered", &sers)));
    let space = xml::parse(xml.as_bytes()).expect("a chart part");
    let plot = space.find("c:barChart").expect("the plot");
    assert_eq!(
        read_series(plot, false, &[], super::super::MAX_LABEL).len(),
        256,
        "the reader's cap"
    );
    assert_eq!(
        chart_of_part(&space, None),
        WordChart::Stays {
            kind: "barChart".to_string(),
            why: Stays::TooBig
        }
    );
}

/// A line chart Word writes with no markers gives each series the symbol "none" (the workbook's rule, `Kind::of_plot`).
#[test]
fn a_line_with_no_markers_converts_as_one() {
    let sers = ser(
        0,
        "Desktop",
        &["Jan", "Feb"],
        &["186", "305"],
        "General",
        r#"<c:marker><c:symbol val="none"/></c:marker>"#,
    );
    let plot = format!(
        r#"<c:lineChart><c:grouping val="standard"/>{sers}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart>{AXES}"#
    );
    assert_eq!(converts(&part(&plot)).0.kind, Kind::Line(Markers::Hidden));
}

/// `c:dispBlanksAs` reads as the workbook reads it (`Blanks::of_xml`): a part with none draws its blanks as gaps.
#[test]
fn a_parts_blanks_are_drawn_as_it_says() {
    let plot = format!(
        r#"<c:lineChart><c:grouping val="standard"/>{}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart>{AXES}"#,
        ser(
            0,
            "Desktop",
            &["Jan", "Feb", "Mar"],
            &["186", "", "305"],
            "General",
            ""
        )
    );
    for (val, want) in [
        (Some("span"), Blanks::Span),
        (Some("zero"), Blanks::Zero),
        (Some("gap"), Blanks::Gap),
        (None, Blanks::Gap),
    ] {
        let blanks = val.map_or(String::new(), |v| format!(r#"<c:dispBlanksAs val="{v}"/>"#));
        let xml = part(&plot).replacen("</c:chart>", &format!("{blanks}</c:chart>"), 1);
        assert_eq!(converts(&xml).0.blanks, want, "{val:?}");
    }
}

/// One chart through the document: its part from the passthrough under the chart relationship's target, and its `c:externalData`
/// against the part's own relationships as the reader keeps them (`EMBEDDED_PARTS`, read/embed.rs `keep_part_tree`).
#[test]
fn word_chart_reads_the_part_and_its_link_from_the_document() {
    let source = |kind: &str, target: &str| Embedded {
        xml: String::new(),
        refs: vec![EmbeddedRef {
            id: "rId5".to_string(),
            kind: kind.to_string(),
            target: target.to_string(),
            external: false,
        }],
    };
    let chart = source(rt::CHART, CHART_PART);
    let linked = part_with(
        "",
        &format!("{}{AXES}", bar("clustered", &desktop_and_mobile())),
        r#"<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData>"#,
    );
    let mut doc = Document::default();
    assert_eq!(word_chart(&doc, &chart), stays("", Stays::NoPart));
    doc.passthrough
        .insert(CHART_PART.to_string(), Arc::new(linked.into_bytes()));
    let left_out = |doc: &Document| match word_chart(doc, &chart) {
        WordChart::Converts { left_out, .. } => left_out,
        other => panic!("stays: {other:?}"),
    };
    assert_eq!(
        left_out(&doc),
        ["link to another file"],
        "no relationships kept"
    );
    let rels = |external: bool, target: &str| {
        let mut manifest = EmbeddedManifest::default();
        manifest.parts.insert(
            CHART_PART.to_string(),
            EmbeddedPart {
                content_type: "application/vnd.openxmlformats-officedocument.drawingml.chart+xml"
                    .to_string(),
                rels: vec![Rel {
                    id: "rId1".to_string(),
                    kind: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject"
                        .to_string(),
                    target: target.to_string(),
                    external,
                }],
            },
        );
        Arc::new(manifest.to_bytes())
    };
    doc.passthrough.insert(
        EMBEDDED_PARTS.to_string(),
        rels(true, r"file:///C:\Data\My%20Budget.xlsx"),
    );
    assert_eq!(left_out(&doc), ["link to My Budget.xlsx"]);
    doc.passthrough.insert(
        EMBEDDED_PARTS.to_string(),
        rels(false, "word/embeddings/Microsoft_Excel_Worksheet.xlsx"),
    );
    assert!(
        left_out(&doc).is_empty(),
        "the embedded workbook is no link"
    );
    // An Office 2016 chart stays, named by its layout.
    let cx = r#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"><cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="waterfall"/></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"#;
    doc.passthrough.insert(
        "word/charts/chartEx1.xml".to_string(),
        Arc::new(cx.as_bytes().to_vec()),
    );
    assert_eq!(
        word_chart(&doc, &source(rt::CHART_EX, "word/charts/chartEx1.xml")),
        stays("waterfall", Stays::Kind)
    );
}

#[test]
#[cfg_attr(
    not(feature = "super-fixtures"),
    ignore = "test/fixtures/sheets stays in Super"
)]
fn the_workbook_parts_the_deck_fixture_lifts_convert_as_expected() {
    let chart = |book: &str, part: &str| {
        let path = format!(
            "{}/../../../test/fixtures/sheets/{book}",
            env!("CARGO_MANIFEST_DIR")
        );
        let pkg = crate::package::Package::open(&std::fs::read(path).expect("the workbook"))
            .expect("a package");
        let space = pkg
            .xml(&format!("xl/charts/{part}"))
            .expect("the part reads")
            .expect("the workbook holds the part");
        chart_of_part(&space, None)
    };
    for part in ["chart1.xml", "chart12.xml"] {
        let got = chart("excel-charts.xlsx", part);
        assert!(matches!(got, WordChart::Converts { .. }), "{part}: {got:?}");
    }
    let combo = chart("excel-everything.xlsx", "chart2.xml");
    assert!(
        matches!(
            combo,
            WordChart::Stays {
                why: Stays::Combo,
                ..
            }
        ),
        "a column and line combo: {combo:?}"
    );
    let WordChart::Converts { left_out, .. } = chart("excel-everything.xlsx", "chart3.xml") else {
        panic!("a column with a trendline converts");
    };
    assert!(left_out.iter().any(|l| l == "trendline"), "{left_out:?}");
}
