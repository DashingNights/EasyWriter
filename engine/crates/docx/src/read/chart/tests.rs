use super::*;
use ew_doc::THEME_COLORS;

const NS: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

fn space(plot: &str) -> El {
    let x = format!(
        r#"<c:chartSpace {NS}><c:chart><c:plotArea>{plot}</c:plotArea></c:chart></c:chartSpace>"#
    );
    crate::xml::parse(x.as_bytes()).unwrap()
}

fn theme() -> Vec<Rgb> {
    THEME_COLORS.to_vec()
}

fn ser(i: usize, name: &str, color: Option<&str>, cats: &[&str], vals: &[&str]) -> String {
    let fill = color.map_or(String::new(), |c| {
        format!(r#"<c:spPr><a:solidFill><a:srgbClr val="{c}"/></a:solidFill></c:spPr>"#)
    });
    let cat_pts: String = cats
        .iter()
        .enumerate()
        .map(|(k, c)| format!(r#"<c:pt idx="{k}"><c:v>{c}</c:v></c:pt>"#))
        .collect();
    let val_pts: String = vals
        .iter()
        .enumerate()
        .map(|(k, v)| format!(r#"<c:pt idx="{k}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    format!(
        r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{name}</c:v></c:pt></c:strCache></c:strRef></c:tx>{fill}<c:cat><c:strRef><c:strCache><c:ptCount val="{nc}"/>{cat_pts}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{nv}"/>{val_pts}</c:numCache></c:numRef></c:val></c:ser>"#,
        nc = cats.len(),
        nv = vals.len()
    )
}

fn filled(items: &[GraphicItem]) -> Vec<(Rgb, f32, f32)> {
    items
        .iter()
        .filter_map(|it| match it {
            GraphicItem::Path {
                segs,
                fill: Some(c),
                ..
            } => {
                let ys: Vec<f32> = segs
                    .iter()
                    .filter_map(|s| match s {
                        PathSeg::Move(_, y) | PathSeg::Line(_, y) => Some(*y),
                        _ => None,
                    })
                    .collect();
                let lo = ys.iter().copied().fold(f32::INFINITY, f32::min);
                let hi = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                Some((*c, lo, hi))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn clustered_columns_draw_one_bar_per_point() {
    let plot = format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}{}<c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/><c:majorGridlines/></c:valAx>"#,
        ser(
            0,
            "North",
            Some("FF0000"),
            &["Q1", "Q2", "Q3"],
            &["4", "8", "2"]
        ),
        ser(
            1,
            "South",
            Some("00FF00"),
            &["Q1", "Q2", "Q3"],
            &["2", "6", "4"]
        ),
    );
    let items = chart_items(&space(&plot), &theme(), 300.0, 200.0);
    let bars = filled(&items);
    assert_eq!(bars.len(), 6);
    let heights: Vec<f32> = bars.iter().map(|(_, lo, hi)| hi - lo).collect();
    // Scale 0..8: North Q2 is the full plot height, North Q1 half of it.
    assert!((heights[1] / heights[0] - 2.0).abs() < 1e-3, "{heights:?}");
    // South (second series) Q1 is 2 of 8, Q2 is 6 of 8.
    assert!((heights[3] / heights[1] - 0.25).abs() < 1e-3, "{heights:?}");
    assert!((heights[4] / heights[1] - 0.75).abs() < 1e-3, "{heights:?}");
    assert_eq!(bars[0].0, Rgb(0xff, 0, 0));
    assert_eq!(bars[3].0, Rgb(0, 0xff, 0));
    assert!(
        items
            .iter()
            .any(|it| matches!(it, GraphicItem::Text { text, .. } if text == "Q2"))
    );
}

#[test]
fn data_labels_show_the_values() {
    let texts = |items: &[GraphicItem]| -> Vec<String> {
        items
            .iter()
            .filter_map(|it| {
                if let GraphicItem::Text { text, .. } = it {
                    Some(text.clone())
                } else {
                    None
                }
            })
            .collect()
    };
    let labels = r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/></c:dLbls>"#;
    let plot = format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{}{labels}<c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/></c:valAx>"#,
        ser(0, "North", None, &["Q1", "Q2"], &["4.25", "17"]),
    );
    let shown = texts(&chart_items(&space(&plot), &theme(), 300.0, 200.0));
    assert!(
        shown.contains(&"4.25".to_string()) && shown.contains(&"17".to_string()),
        "{shown:?}"
    );
    let pie = format!(
        r#"<c:pieChart><c:varyColors val="1"/>{}{labels}</c:pieChart>"#,
        ser(0, "S", None, &["A", "B"], &["1", "3"])
    );
    let shown = texts(&chart_items(&space(&pie), &theme(), 200.0, 150.0));
    assert!(shown.contains(&"3".to_string()), "{shown:?}");
    // Without `c:dLbls`, no values are written next to the points.
    let plain = plot.replace(labels, "");
    assert!(
        !texts(&chart_items(&space(&plain), &theme(), 300.0, 200.0)).contains(&"4.25".to_string())
    );
}

#[test]
fn pie_draws_one_slice_per_point() {
    let plot = format!(
        r#"<c:pieChart><c:varyColors val="1"/>{}</c:pieChart>"#,
        ser(
            0,
            "Share",
            None,
            &["A", "B", "C", "D"],
            &["50", "25", "15", "10"]
        )
    );
    let items = chart_items(&space(&plot), &theme(), 200.0, 150.0);
    let slices = filled(&items);
    assert_eq!(slices.len(), 4);
    assert_eq!(slices[0].0, theme()[4], "first slice is accent1");
}

#[test]
fn doughnut_slices_are_annuli() {
    let plot = format!(
        r#"<c:doughnutChart><c:varyColors val="1"/>{}<c:holeSize val="50"/></c:doughnutChart>"#,
        ser(0, "S", None, &["A", "B"], &["1", "3"])
    );
    let items = chart_items(&space(&plot), &theme(), 200.0, 150.0);
    assert_eq!(
        items
            .iter()
            .filter(|it| matches!(it, GraphicItem::Path { fill: Some(_), .. }))
            .count(),
        2
    );
}

#[test]
fn nice_scale_rounds_to_round_steps() {
    assert_eq!(
        nice_scale(0.0, 22.3, true, None, None),
        Scale {
            lo: 0.0,
            hi: 25.0,
            step: 5.0
        }
    );
    assert_eq!(
        nice_scale(0.0, 100.0, true, None, None),
        Scale {
            lo: 0.0,
            hi: 120.0,
            step: 20.0
        }
    );
    assert_eq!(nice_scale(0.0, 22.3, true, Some(0.0), Some(30.0)).hi, 30.0);
    let flat = nice_scale(0.0, 0.0, true, None, None);
    assert!(
        flat.lo == 0.0 && (flat.hi - 1.2).abs() < 1e-9 && flat.step == 0.2,
        "{flat:?}"
    );
}

#[test]
fn hostile_values_never_panic() {
    let bodies = [
        format!(
            r#"<c:barChart><c:barDir val="col"/><c:grouping val="stacked"/><c:gapWidth val="-9999999999999999999999"/><c:overlap val="NaN"/>{}<c:axId val="1"/></c:barChart><c:valAx><c:axId val="1"/><c:scaling><c:max val="1e400"/><c:min val="-1e308"/></c:scaling></c:valAx>"#,
            r#"<c:ser><c:tx><c:v>x</c:v></c:tx><c:cat><c:strRef><c:strCache><c:ptCount val="99999999999"/><c:pt idx="18446744073709551615"><c:v>a</c:v></c:pt><c:pt idx="-3"><c:v>b</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="3"/><c:pt idx="0"><c:v>1e400</c:v></c:pt><c:pt idx="1"><c:v>NaN</c:v></c:pt><c:pt idx="2"><c:v>-1e308</c:v></c:pt><c:pt idx="99999"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:ser><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>1e308</c:v></c:pt><c:pt idx="0"><c:v>1e308</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>"#
        ),
        r#"<c:scatterChart><c:ser><c:xVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>-1e308</c:v></c:pt><c:pt idx="1"><c:v>1e308</c:v></c:pt></c:numLit></c:xVal><c:yVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit></c:yVal></c:ser></c:scatterChart>"#.to_string(),
        r#"<c:pieChart><c:ser><c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>-4</c:v></c:pt><c:pt idx="1"><c:v>1e308</c:v></c:pt></c:numLit></c:val><c:dPt><c:idx val="9999999999999"/></c:dPt></c:ser><c:firstSliceAng val="-9"/></c:pieChart>"#.to_string(),
        // Hundreds of types that together declare far more than the caps, on two axes whose ids repeat, name nothing or are no
        // number.
        (0..600)
            .map(|i| {
                let ty = ["lineChart", "barChart", "areaChart"][i % 3];
                let id = ["1", "1", "9", "x", ""][i % 5];
                format!(r#"<c:{ty}><c:grouping val="stacked"/><c:ser><c:val><c:numLit><c:ptCount val="10000"/><c:pt idx="0"><c:v>1e308</c:v></c:pt></c:numLit></c:val></c:ser><c:axId val="{id}"/><c:axId/></c:{ty}>"#)
            })
            .chain([r#"<c:valAx><c:axId val="1"/></c:valAx>"#.repeat(300)])
            .collect(),
        "<c:lineChart/><c:barChart/>".repeat(300),
        // Scatters that name one axis for both directions, or an axis of another kind.
        r#"<c:scatterChart><c:ser><c:yVal><c:numLit><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:yVal></c:ser><c:axId val="1"/><c:axId val="1"/></c:scatterChart><c:scatterChart><c:ser/><c:axId val="2"/></c:scatterChart><c:catAx><c:axId val="2"/></c:catAx><c:valAx><c:axId val="1"/></c:valAx>"#.to_string(),
    ];
    for body in &bodies {
        let s = space(body);
        for (w, h) in [
            (0.0, 10.0),
            (f32::NAN, 10.0),
            (-1.0, 1.0),
            (1e30, 1e30),
            (50.0, 40.0),
        ] {
            let _ = chart_items(&s, &theme(), w, h);
        }
    }
    assert!(chart_items(&space(&bodies[0]), &theme(), f32::NAN, 10.0).is_empty());
    assert!(chart_items(&El::default(), &theme(), 100.0, 100.0).is_empty());
}

fn texts(items: &[GraphicItem]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|it| {
            if let GraphicItem::Text { text, .. } = it {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn unsupported_chart_types_draw_a_placeholder() {
    let ser = r#"<c:ser><c:val><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:val></c:ser>"#;
    let title = r#"<c:title><c:tx><c:rich><a:p><a:r><a:t>Skills</a:t></a:r></a:p></c:rich></c:tx></c:title>"#;
    let x = format!(
        r#"<c:chartSpace {NS}><c:chart>{title}<c:plotArea><c:bubbleChart>{ser}</c:bubbleChart></c:plotArea></c:chart></c:chartSpace>"#
    );
    let bubble = chart_items(
        &crate::xml::parse(x.as_bytes()).unwrap(),
        &theme(),
        300.0,
        200.0,
    );
    assert_eq!(
        texts(&bubble),
        ["Skills", "Bubble chart (not supported yet)"]
    );
    let framed = bubble.iter().any(|it| matches!(it, GraphicItem::Shape { rect, stroke: Some(_), .. } if *rect == [0.0, 0.0, 300.0, 200.0]));
    assert!(framed, "a light border marks the chart's frame: {bubble:?}");

    let stock = chart_items(
        &space(&format!("<c:stockChart>{ser}{ser}{ser}</c:stockChart>")),
        &theme(),
        300.0,
        200.0,
    );
    assert_eq!(texts(&stock), ["Stock chart (not supported yet)"]);
    let other = chart_items(
        &space(&format!("<c:fancyChart>{ser}</c:fancyChart>")),
        &theme(),
        300.0,
        200.0,
    );
    assert_eq!(texts(&other), ["Chart (not supported yet)"]);
    let combo = chart_items(
        &space(&format!(
            "<c:stockChart>{ser}</c:stockChart><c:lineChart>{ser}</c:lineChart>"
        )),
        &theme(),
        300.0,
        200.0,
    );
    assert_eq!(texts(&combo), ["Stock chart (not supported yet)"]);
}

fn plot_of(name: &str, options: &str, sers: &str, axes: &[u32]) -> String {
    let ids: String = axes
        .iter()
        .map(|id| format!(r#"<c:axId val="{id}"/>"#))
        .collect();
    format!("<c:{name}>{options}{sers}{ids}</c:{name}>")
}

fn axis_of(name: &str, id: u32, side: &str, holds: &str) -> String {
    format!(r#"<c:{name}><c:axId val="{id}"/><c:axPos val="{side}"/>{holds}</c:{name}>"#)
}

fn scatter_ser(color: &str, xs: &[&str], ys: &[&str]) -> String {
    let pts = |vals: &[&str]| -> String {
        vals.iter()
            .enumerate()
            .map(|(k, v)| format!(r#"<c:pt idx="{k}"><c:v>{v}</c:v></c:pt>"#))
            .collect()
    };
    format!(
        r#"<c:ser><c:spPr><a:ln w="12700"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></a:ln></c:spPr><c:xVal><c:numLit>{}</c:numLit></c:xVal><c:yVal><c:numLit>{}</c:numLit></c:yVal></c:ser>"#,
        pts(xs),
        pts(ys)
    )
}

const RED: Rgb = Rgb(0xff, 0, 0);
const BLUE: Rgb = Rgb(0, 0, 0xff);
const COLUMNS: &str = r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#;
const BARS: &str = r#"<c:barDir val="bar"/><c:grouping val="clustered"/>"#;

fn line_of(items: &[GraphicItem], color: Rgb) -> Vec<(f32, f32)> {
    let lines: Vec<_> = items
        .iter()
        .filter_map(|it| match it {
            GraphicItem::Path { segs, stroke, .. } if *stroke == Some(color) => Some(segs),
            _ => None,
        })
        .collect();
    let [line] = lines.as_slice() else {
        panic!("one line in {color:?}: {items:?}");
    };
    line.iter()
        .filter_map(|s| match s {
            PathSeg::Move(x, y) | PathSeg::Line(x, y) => Some((*x, *y)),
            _ => None,
        })
        .collect()
}

/// The left, top, right and bottom of each bar filled with `color`.
fn bars_of(items: &[GraphicItem], color: Rgb) -> Vec<[f32; 4]> {
    items
        .iter()
        .filter_map(|it| match it {
            GraphicItem::Path { segs, fill, .. } if *fill == Some(color) => match segs.as_slice() {
                [PathSeg::Move(x0, y0), _, PathSeg::Line(x1, y1), ..] => Some([*x0, *y0, *x1, *y1]),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// An axis's tick labels: the numbers among the texts aligned `align`, each with its rectangle.
fn ticks(items: &[GraphicItem], align: TextAlign) -> Vec<(f64, [f32; 4])> {
    items
        .iter()
        .filter_map(|it| match it {
            GraphicItem::Text {
                rect,
                text,
                align: a,
                ..
            } if *a == align => Some((text.parse().ok()?, *rect)),
            _ => None,
        })
        .collect()
}

/// Whether `place` is where value `v` stands between the first and last of `ticks`, along `x` (0) or `y` (1).
fn stands_at(ticks: &[(f64, [f32; 4])], along: usize, v: f64, place: f32) -> bool {
    let [(v0, r0), .., (v1, r1)] = ticks else {
        panic!("an axis shows two ticks or more: {ticks:?}");
    };
    let mid = |r: &[f32; 4]| r[along] + r[along + 2] / 2.0;
    let want = mid(r0) + ((v - v0) / (v1 - v0)) as f32 * (mid(r1) - mid(r0));
    (want - place).abs() < 0.01
}

#[test]
fn columns_and_a_line_on_two_value_axes_draw_each_to_its_own_scale() {
    let cats = ["Jan", "Feb"];
    let plot = [
        plot_of(
            "barChart",
            COLUMNS,
            &ser(0, "Sales", Some("FF0000"), &cats, &["10", "18"]),
            &[1, 2],
        ),
        plot_of(
            "lineChart",
            "",
            &ser(1, "Margin", None, &cats, &["0.2", "0.3"]).replace(
                "<c:cat>",
                r#"<c:spPr><a:ln><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln></c:spPr><c:cat>"#,
            ),
            &[3, 4],
        ),
        axis_of("catAx", 1, "b", ""),
        axis_of("valAx", 2, "l", ""),
        axis_of("valAx", 4, "r", ""),
        axis_of("catAx", 3, "b", r#"<c:delete val="1"/>"#),
    ]
    .concat();
    let items = with_legend(&plot, "b", 300.0, 200.0);
    let words = texts(&items);
    for name in ["Sales", "Margin", "Jan", "Feb"] {
        assert_eq!(
            words.iter().filter(|t| **t == name).count(),
            1,
            "{name} once: {words:?}"
        );
    }
    let (bars, line) = (bars_of(&items, RED), line_of(&items, BLUE));
    let (left, right) = (
        ticks(&items, TextAlign::Right),
        ticks(&items, TextAlign::Left),
    );
    let ([jan, feb], [p, q]) = (bars.as_slice(), line.as_slice()) else {
        panic!("a column and a point a month: {items:?}");
    };
    for (bar, sales, point, margin) in [(jan, 10.0, p, 0.2), (feb, 18.0, q, 0.3)] {
        assert!(
            stands_at(&left, 1, sales, bar[1]),
            "{sales}: {bar:?} on {left:?}"
        );
        assert!(
            stands_at(&right, 1, margin, point.1),
            "{margin}: {point:?} on {right:?}"
        );
        assert!(
            ((bar[0] + bar[2]) / 2.0 - point.0).abs() < 0.01,
            "a point stands on its column's middle: {bar:?} {point:?}"
        );
    }
    assert!(left.iter().all(|(_, r)| r[0] + r[2] < jan[0]), "{left:?}");
    assert!(right.iter().all(|(_, r)| r[0] > feb[2]), "{right:?}");
}

#[test]
fn a_line_beside_columns_takes_the_next_accent_and_name() {
    let cats = ["Q1", "Q2"];
    let plot = [
        plot_of(
            "barChart",
            COLUMNS,
            &ser(0, "Sales", None, &cats, &["1", "2"]),
            &[1, 2],
        ),
        plot_of(
            "lineChart",
            "",
            &ser(1, "", None, &cats, &["3", "4"]),
            &[1, 2],
        ),
        axis_of("catAx", 1, "b", ""),
        axis_of("valAx", 2, "l", ""),
    ]
    .concat();
    let items = with_legend(&plot, "r", 300.0, 200.0);
    assert_eq!(bars_of(&items, theme()[4]).len(), 2, "accent1: {items:?}");
    assert_eq!(line_of(&items, theme()[5]).len(), 2, "accent2");
    assert!(texts(&items).contains(&"Series 2"), "{:?}", texts(&items));
}

#[test]
fn a_line_beside_columns_stands_in_their_bands_under_mid_cat() {
    let cats = ["Q1", "Q2", "Q3"];
    let plot = [
        plot_of(
            "barChart",
            COLUMNS,
            &ser(0, "Sales", Some("FF0000"), &cats, &["1", "2", "3"]),
            &[1, 2],
        ),
        plot_of(
            "lineChart",
            "",
            &ser(1, "Trend", Some("0000FF"), &cats, &["3", "2", "1"]),
            &[1, 2],
        ),
        axis_of("catAx", 1, "b", ""),
        axis_of("valAx", 2, "l", r#"<c:crossBetween val="midCat"/>"#),
    ]
    .concat();
    let items = chart_items(&space(&plot), &theme(), 300.0, 200.0);
    let middles: Vec<f32> = bars_of(&items, RED)
        .iter()
        .map(|[left, _, right, _]| (left + right) / 2.0)
        .collect();
    let points: Vec<f32> = line_of(&items, BLUE).iter().map(|(x, _)| *x).collect();
    assert_eq!((middles.len(), points.len()), (3, 3), "{items:?}");
    assert!(
        middles
            .iter()
            .zip(&points)
            .all(|(m, x)| (m - x).abs() < 0.01),
        "columns at {middles:?}, points at {points:?}"
    );
}

#[test]
fn a_side_legend_reverses_stacked_columns_among_themselves() {
    let cats = ["Q1", "Q2"];
    let sers = |first: usize, names: [&str; 2]| -> String {
        names
            .iter()
            .zip(first..)
            .map(|(name, i)| ser(i, name, None, &cats, &["1", "2"]))
            .collect()
    };
    let plot = [
        plot_of(
            "barChart",
            r#"<c:barDir val="col"/><c:grouping val="stacked"/>"#,
            &sers(0, ["A", "B"]),
            &[1, 2],
        ),
        plot_of("lineChart", "", &sers(2, ["C", "D"]), &[1, 2]),
        axis_of("catAx", 1, "b", ""),
        axis_of("valAx", 2, "l", ""),
    ]
    .concat();
    let items = with_legend(&plot, "r", 300.0, 200.0);
    let names: Vec<&str> = texts(&items)
        .into_iter()
        .filter(|t| ["A", "B", "C", "D"].contains(t))
        .collect();
    assert_eq!(names, ["B", "A", "C", "D"]);
}

#[test]
fn the_caps_hold_over_all_types_of_a_chart_together() {
    let drawn = |columns: usize, lines: usize, declared: usize| {
        let ser = format!(
            r#"<c:ser><c:val><c:numLit><c:ptCount val="{declared}"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:val></c:ser>"#
        );
        let plot = plot_of("barChart", COLUMNS, &ser.repeat(columns), &[1])
            + &plot_of("lineChart", "", &ser.repeat(lines), &[1]);
        let items = chart_items(&space(&plot), &theme(), 300.0, 200.0);
        let paths = |filled: bool| {
            items
                .iter()
                .filter(
                    |it| matches!(it, GraphicItem::Path { fill, .. } if fill.is_some() == filled),
                )
                .count()
        };
        (paths(true), paths(false))
    };
    assert_eq!(drawn(6, 20, 10_000), (6, MAX_CELLS / 10_000 - 6));
    assert_eq!(drawn(200, 200, 1), (200, MAX_SERIES - 200));
}

#[test]
fn types_that_cannot_share_one_plot_draw_the_placeholder() {
    let s = ser(0, "S", None, &["a", "b"], &["1", "2"]);
    let columns = plot_of("barChart", COLUMNS, &s, &[1, 2]);
    let line = |axis: u32| plot_of("lineChart", "", &s, &[1, axis]);
    let xy = scatter_ser("FF0000", &["1", "2"], &["3", "4"]);
    let axes =
        axis_of("catAx", 1, "b", "") + &[2, 3, 4].map(|id| axis_of("valAx", id, "l", "")).concat();
    let shares = r#"<c:barDir val="col"/><c:grouping val="percentStacked"/>"#;
    for (what, types) in [
        (
            "a pie beside columns",
            columns.clone() + &plot_of("pieChart", "", &s, &[]),
        ),
        (
            "two pies",
            plot_of("pieChart", "", &s, &[]) + &plot_of("pieChart", "", &s, &[]),
        ),
        (
            "bars beside a line",
            plot_of("barChart", BARS, &s, &[1, 2]) + &line(2),
        ),
        (
            "a scatter beside columns",
            columns.clone() + &plot_of("scatterChart", "", &xy, &[2, 3]),
        ),
        ("a third value axis", columns + &line(3) + &line(4)),
        (
            "shares and values on one axis",
            plot_of("barChart", shares, &s, &[1, 2]) + &line(2),
        ),
    ] {
        let items = chart_items(&space(&(types + &axes)), &theme(), 300.0, 200.0);
        assert_eq!(
            texts(&items),
            ["Combo chart (not supported yet)"],
            "{what}: {items:?}"
        );
    }
}

#[test]
fn a_type_with_no_series_does_not_count() {
    let line = plot_of(
        "lineChart",
        "",
        &ser(0, "S", Some("0000FF"), &["a", "b"], &["1", "2"]),
        &[1, 3],
    );
    let axes = axis_of("catAx", 1, "b", "")
        + &axis_of(
            "valAx",
            2,
            "l",
            r#"<c:scaling><c:max val="100"/></c:scaling>"#,
        )
        + &axis_of("valAx", 3, "r", "");
    for empty in [
        "<c:stockChart/>",
        "<c:pieChart/>",
        r#"<c:barChart><c:axId val="1"/><c:axId val="2"/></c:barChart>"#,
    ] {
        let items = chart_items(
            &space(&format!("{empty}{line}{axes}")),
            &theme(),
            300.0,
            200.0,
        );
        let (_, y) = line_of(&items, BLUE)[1];
        let own = ticks(&items, TextAlign::Right);
        assert!(stands_at(&own, 1, 2.0, y), "{empty}: {y} on {own:?}");
        assert!(own.iter().all(|(v, _)| *v < 100.0), "its own axis: {own:?}");
    }
}

#[test]
fn horizontal_bars_on_two_axes_put_the_second_at_the_top() {
    let cats = ["a", "b"];
    let plot = [
        plot_of(
            "barChart",
            BARS,
            &ser(0, "Units", Some("FF0000"), &cats, &["10", "18"]),
            &[1, 2],
        ),
        plot_of(
            "barChart",
            BARS,
            &ser(1, "Rate", Some("0000FF"), &cats, &["0.2", "0.3"]),
            &[1, 3],
        ),
        axis_of("catAx", 1, "l", ""),
        axis_of("valAx", 2, "b", ""),
        axis_of("valAx", 3, "t", ""),
    ]
    .concat();
    let items = chart_items(&space(&plot), &theme(), 300.0, 200.0);
    let (units, rate) = (bars_of(&items, RED), bars_of(&items, BLUE));
    let (top, bottom): (Vec<_>, Vec<_>) = ticks(&items, TextAlign::Center)
        .into_iter()
        .partition(|(_, r)| r[1] < 100.0);
    assert!(
        stands_at(&bottom, 0, 18.0, units[1][2]),
        "{units:?} {bottom:?}"
    );
    assert!(stands_at(&top, 0, 0.3, rate[1][2]), "{rate:?} {top:?}");
    assert!(
        top.iter().all(|(_, r)| r[1] + r[3] < rate[1][1]),
        "above the bars: {top:?}"
    );
}

#[test]
fn scatters_share_one_horizontal_scale_over_all_their_points() {
    let plot = [
        plot_of(
            "scatterChart",
            "",
            &scatter_ser("FF0000", &["1", "4"], &["10", "18"]),
            &[1, 2],
        ),
        plot_of(
            "scatterChart",
            "",
            &scatter_ser("0000FF", &["2", "40"], &["0.2", "0.3"]),
            &[3, 4],
        ),
        axis_of(
            "valAx",
            1,
            "b",
            r#"<c:scaling><c:max val="5"/></c:scaling>"#,
        ),
        axis_of("valAx", 2, "l", ""),
        axis_of("valAx", 3, "b", r#"<c:delete val="1"/>"#),
        axis_of("valAx", 4, "r", ""),
    ]
    .concat();
    let items = chart_items(&space(&plot), &theme(), 300.0, 200.0);
    let across = ticks(&items, TextAlign::Center);
    for (color, align, points) in [
        (RED, TextAlign::Right, [(1.0, 10.0), (4.0, 18.0)]),
        (BLUE, TextAlign::Left, [(2.0, 0.2), (40.0, 0.3)]),
    ] {
        let up = ticks(&items, align);
        for ((x, y), (vx, vy)) in line_of(&items, color).into_iter().zip(points) {
            assert!(stands_at(&across, 0, vx, x), "{vx}: {x} on {across:?}");
            assert!(stands_at(&up, 1, vy, y), "{vy}: {y} on {up:?}");
        }
    }
}

#[test]
fn the_second_value_axis_shows_what_the_file_shows_of_it() {
    let items = |second: &str| {
        let plot = [
            plot_of(
                "barChart",
                COLUMNS,
                &ser(0, "Sales", Some("FF0000"), &["a", "b"], &["10", "18"]),
                &[1, 2],
            ),
            plot_of(
                "lineChart",
                "",
                &ser(1, "Margin", Some("0000FF"), &["a", "b"], &["0.2", "0.35"]),
                &[1, 3],
            ),
            axis_of("catAx", 1, "b", ""),
            axis_of(
                "valAx",
                2,
                "l",
                r#"<c:title><c:tx><c:v>Units</c:v></c:tx></c:title>"#,
            ),
            axis_of("valAx", 3, "r", second),
        ]
        .concat();
        chart_items(&space(&plot), &theme(), 300.0, 200.0)
    };
    let title = r#"<c:title><c:tx><c:v>Share of the total</c:v></c:tx></c:title>"#;
    let shown = items(&format!("{title}<c:majorGridlines/>"));
    let (margin, grid) = (ticks(&shown, TextAlign::Left), |items: &[GraphicItem]| {
        items
            .iter()
            .filter(|it| {
                matches!(
                    it,
                    GraphicItem::Path {
                        stroke: Some(GRID),
                        ..
                    }
                )
            })
            .count()
    });
    assert_eq!(grid(&shown), margin.len(), "a gridline a tick");
    let rect = |name: &str| {
        shown.iter().find_map(|it| match it {
            GraphicItem::Text { rect, text, .. } if text == name => Some(*rect),
            _ => None,
        })
    };
    let (units, share) = (
        rect("Units").expect("the first axis's title"),
        rect("Share of the total").expect("the second axis's title"),
    );
    assert!(
        units[1] == share[1] && units[0] + units[2] <= share[0],
        "side by side: {units:?} {share:?}"
    );
    let unlabelled = items(r#"<c:tickLblPos val="none"/>"#);
    assert!(ticks(&unlabelled, TextAlign::Left).is_empty());
    let deleted = items(&format!(r#"<c:delete val="1"/>{title}<c:majorGridlines/>"#));
    assert_eq!(grid(&deleted), 0);
    assert!(ticks(&deleted, TextAlign::Left).is_empty());
    assert!(!texts(&deleted).contains(&"Share of the total"));
    // Its scale runs from 0 to 0.4, and the first axis's from 0 to 20.
    let bars = bars_of(&deleted, RED);
    let (_, y) = line_of(&deleted, BLUE)[1];
    let left = ticks(&deleted, TextAlign::Right);
    assert!(stands_at(&left, 1, 0.35 * 50.0, y), "{y} on {left:?}");
    assert!(stands_at(&left, 1, 18.0, bars[1][1]), "{bars:?} {left:?}");
}

#[test]
fn the_categories_and_the_automatic_title_are_the_whole_chart_s() {
    let bare = r#"<c:ser><c:tx><c:v>Sales</c:v></c:tx><c:val><c:numLit><c:pt idx="0"><c:v>5</c:v></c:pt></c:numLit></c:val></c:ser>"#;
    let part = |types: &str| {
        let x = format!(
            r#"<c:chartSpace {NS}><c:chart><c:title/><c:plotArea>{types}{}{}</c:plotArea></c:chart></c:chartSpace>"#,
            axis_of("catAx", 1, "b", ""),
            axis_of("valAx", 2, "l", "")
        );
        chart_items(
            &crate::xml::parse(x.as_bytes()).unwrap(),
            &theme(),
            300.0,
            200.0,
        )
    };
    let columns = plot_of("barChart", COLUMNS, bare, &[1, 2]);
    let line = plot_of(
        "lineChart",
        "",
        &ser(1, "Margin", None, &["Q1", "Q2", "Q3"], &["1", "2", "3"]),
        &[1, 2],
    );
    assert!(texts(&part(&columns)).contains(&"Sales"), "a lone series");
    let both = part(&(columns + &line));
    let words = texts(&both);
    assert!(
        ["Q1", "Q2", "Q3"].iter().all(|c| words.contains(c)),
        "{words:?}"
    );
    assert!(!words.contains(&"Sales"), "two series: {words:?}");
    // The first type stands on a category axis the file hides, and the second on one it shows.
    let types = plot_of("barChart", COLUMNS, bare, &[8, 9])
        + &plot_of(
            "lineChart",
            "",
            &ser(1, "Margin", None, &["Q1", "Q2"], &["1", "2"]),
            &[1, 2],
        )
        + &axis_of("catAx", 8, "b", r#"<c:delete val="1"/>"#)
        + &axis_of("valAx", 9, "r", "");
    let hidden_first = part(&types);
    assert!(
        texts(&hidden_first).contains(&"Q1"),
        "{:?}",
        texts(&hidden_first)
    );
}

fn radar_chart(style: &str, sers: &[String]) -> Vec<GraphicItem> {
    let plot = format!(
        r#"<c:radarChart><c:radarStyle val="{style}"/>{}</c:radarChart><c:valAx><c:majorGridlines/></c:valAx>"#,
        sers.concat()
    );
    chart_items(&space(&plot), &theme(), 300.0, 220.0)
}

#[test]
fn radar_charts_draw_spokes_grid_and_series_polygons() {
    let cats = ["Speed", "Power", "Range", "Armor", "Luck"];
    let sers = [
        ser(0, "A", Some("FF0000"), &cats, &["3", "4", "5", "2", "1"]),
        ser(1, "B", Some("0000FF"), &cats, &["2", "2", "3", "5", "4"]),
    ];
    let std = radar_chart("standard", &sers);
    assert!(
        !texts(&std).iter().any(|t| t.contains("not supported")),
        "{std:?}"
    );
    for c in cats {
        assert!(
            texts(&std).contains(&c),
            "category label {c}: {:?}",
            texts(&std)
        );
    }
    let stroked = |items: &[GraphicItem], col: Rgb| {
        items.iter().filter(|it| matches!(it, GraphicItem::Path { stroke: Some(c), segs, .. } if *c == col && segs.len() == 6)).count()
    };
    assert_eq!(
        stroked(&std, Rgb(0xff, 0, 0)),
        1,
        "one closed pentagon per series: {std:?}"
    );
    assert_eq!(stroked(&std, Rgb(0, 0, 0xff)), 1);
    assert!(filled(&std).is_empty(), "standard radar is not filled");
    assert!(!std.iter().any(|it| matches!(
        it,
        GraphicItem::Shape {
            kind: ShapeKind::Ellipse,
            ..
        }
    )));
    // 5 spokes (2 segs each) plus grid pentagons.
    let spokes = std.iter().filter(|it| matches!(it, GraphicItem::Path { stroke: Some(c), segs, .. } if *c == GRID && segs.len() == 2)).count();
    assert_eq!(spokes, 5);
    assert!(std.iter().any(|it| matches!(it, GraphicItem::Path { stroke: Some(c), segs, .. } if *c == GRID && segs.len() == 6)));

    let marked = radar_chart("marker", &sers);
    let dots = marked
        .iter()
        .filter(|it| {
            matches!(
                it,
                GraphicItem::Shape {
                    kind: ShapeKind::Ellipse,
                    ..
                }
            )
        })
        .count();
    assert_eq!(dots, 10, "a marker per point");

    let solid = radar_chart("filled", &sers);
    let f = filled(&solid);
    assert_eq!(f.len(), 2);
    assert!(
        f.iter().any(|(c, ..)| *c == Rgb(0xff, 0, 0))
            && f.iter().any(|(c, ..)| *c == Rgb(0, 0, 0xff))
    );
}

#[test]
fn a_radar_chart_of_many_categories_draws_every_series() {
    let cats: Vec<String> = (0..3000).map(|i| format!("c{i}")).collect();
    let cats: Vec<&str> = cats.iter().map(String::as_str).collect();
    let sers: Vec<String> = (0..45)
        .map(|i| {
            let cats = if i == 0 { cats.as_slice() } else { &[] };
            ser(i, "S", Some("FF0000"), cats, &["1", "2", "3"])
        })
        .collect();
    let polygons = radar_chart("standard", &sers)
        .iter()
        .filter(|it| {
            matches!(
                it,
                GraphicItem::Path {
                    stroke: Some(Rgb(0xff, 0, 0)),
                    ..
                }
            )
        })
        .count();
    assert_eq!(polygons, 45);
}

#[test]
fn radar_charts_show_a_legend() {
    let cats = ["a", "b", "c"];
    let plot = format!(
        "<c:radarChart>{}</c:radarChart>",
        ser(0, "Team", None, &cats, &["1", "2", "3"])
    );
    let items = with_legend(&plot, "r", 300.0, 200.0);
    assert!(texts(&items).contains(&"Team"), "{:?}", texts(&items));
}

#[test]
fn hostile_radar_charts_never_panic() {
    // No categories and no values.
    let empty = r#"<c:ser><c:cat><c:strLit><c:ptCount val="0"/></c:strLit></c:cat><c:val><c:numLit><c:ptCount val="0"/></c:numLit></c:val></c:ser>"#;
    let _ = chart_items(
        &space(&format!("<c:radarChart>{empty}</c:radarChart>")),
        &theme(),
        300.0,
        200.0,
    );
    let none = chart_items(&space("<c:radarChart/>"), &theme(), 300.0, 200.0);
    assert!(none.is_empty(), "{none:?}");
    // One category: a degenerate polygon, nothing to crash on; two as well.
    for n in 1..=2 {
        let cats: Vec<String> = (0..n).map(|i| format!("c{i}")).collect();
        let refs: Vec<&str> = cats.iter().map(String::as_str).collect();
        let vals = vec!["5"; n];
        let items = radar_chart("filled", &[ser(0, "S", None, &refs, &vals)]);
        assert!(texts(&items).contains(&"c0"), "{items:?}");
    }
    // NaN, infinities, junk and a tiny frame.
    let junk = ser(0, "S", None, &["a", "b", "c"], &["NaN", "inf", "1e999"]);
    let _ = radar_chart("filled", &[junk]);
    let small = chart_items(
        &space(&format!(
            "<c:radarChart>{}</c:radarChart>",
            ser(0, "S", None, &["a", "b", "c"], &["1", "2", "3"])
        )),
        &theme(),
        20.0,
        20.0,
    );
    let _ = small;
    // Caps: thousands of categories and series stay bounded.
    let cats: Vec<String> = (0..5000).map(|i| format!("c{i}")).collect();
    let refs: Vec<&str> = cats.iter().map(String::as_str).collect();
    let vals = vec!["1"; 5000];
    let many: Vec<String> = (0..300).map(|i| ser(i, "S", None, &refs, &vals)).collect();
    let items = radar_chart("marker", &many);
    let polygons = items
        .iter()
        .filter(|it| matches!(it, GraphicItem::Path { stroke: Some(c), .. } if *c != GRID))
        .count();
    assert!(polygons <= MAX_RADAR_SERIES, "{polygons}");
    let spokes = items.iter().filter(|it| matches!(it, GraphicItem::Path { stroke: Some(c), segs, .. } if *c == GRID && segs.len() == 2)).count();
    assert_eq!(spokes, MAX_SPOKES);
}

/// Chart items for a chart with a legend at `pos` (`r`, `b`…).
fn with_legend(plot: &str, pos: &str, w: f32, h: f32) -> Vec<GraphicItem> {
    let x = format!(
        r#"<c:chartSpace {NS}><c:chart><c:plotArea>{plot}</c:plotArea><c:legend><c:legendPos val="{pos}"/></c:legend></c:chart></c:chartSpace>"#
    );
    chart_items(&crate::xml::parse(x.as_bytes()).unwrap(), &theme(), w, h)
}

#[test]
fn series_are_capped_to_the_cell_budget() {
    // 256 series each declaring 10,000 points: only the 10 that fit the cell budget are kept.
    let sers: String = (0..256)
        .map(|i| format!(r#"<c:ser><c:idx val="{i}"/><c:val><c:numRef><c:numCache><c:ptCount val="10000"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>"#))
        .collect();
    let plot = format!(
        r#"<c:lineChart><c:grouping val="standard"/>{sers}<c:axId val="1"/></c:lineChart>"#
    );
    let items = chart_items(&space(&plot), &theme(), 300.0, 200.0);
    let strokes = items
        .iter()
        .filter(|it| {
            matches!(
                it,
                GraphicItem::Path {
                    fill: None,
                    stroke: Some(_),
                    ..
                }
            )
        })
        .count();
    assert_eq!(strokes, MAX_CELLS / 10_000);
}

#[test]
fn series_without_values_draw_nothing() {
    let plot = format!(
        r#"<c:areaChart><c:grouping val="standard"/>{}{}<c:axId val="1"/></c:areaChart>"#,
        ser(0, "A", Some("FF0000"), &["Q1", "Q2"], &["4", "8"]),
        ser(1, "Empty", Some("00FF00"), &["Q1", "Q2"], &[]),
    );
    let fills = filled(&chart_items(&space(&plot), &theme(), 300.0, 200.0));
    assert_eq!(fills.len(), 1);
    assert_eq!(fills[0].0, Rgb(0xff, 0, 0));
}

#[test]
fn value_scale_starts_bars_at_zero_for_negative_data() {
    // All-negative data pads below only: the axis ends at zero, as positive data's starts there.
    assert_eq!(
        nice_scale(-10.0, -2.0, true, None, None),
        Scale {
            lo: -12.0,
            hi: 0.0,
            step: 2.0
        }
    );
    assert_eq!(nice_scale(-1050.0, -1000.0, false, None, None).hi, -1000.0);
}

#[test]
fn narrow_line_scales_leave_zero_out_but_bars_keep_it() {
    assert!(narrow(1000.0, 1050.0) && narrow(-1050.0, -1000.0));
    assert!(!narrow(10.0, 100.0) && !narrow(0.0, 1.0));
    assert_eq!(nice_scale(1000.0, 1050.0, false, None, None).lo, 1000.0);
    assert_eq!(nice_scale(1000.0, 1050.0, true, None, None).lo, 0.0);
}

#[test]
fn horizontal_bar_labels_wrap_in_a_column_of_forty_percent() {
    let long = "A category label that is much too long for its column";
    let plot = format!(
        r#"<c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/>{}<c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/></c:valAx>"#,
        ser(0, "S", Some("FF0000"), &[long, "Short"], &["4", "8"]),
    );
    let items = chart_items(&space(&plot), &theme(), 300.0, 200.0);
    let labels: Vec<(&str, f32)> = items
        .iter()
        .filter_map(|it| match it {
            GraphicItem::Text {
                rect,
                text,
                align: TextAlign::Right,
                ..
            } => Some((text.as_str(), rect[2])),
            _ => None,
        })
        .collect();
    assert!(labels.iter().all(|(_, w)| *w <= 0.4 * 300.0), "{labels:?}");
    assert!(
        labels.iter().filter(|(t, _)| long.contains(t)).count() > 1,
        "wrapped: {labels:?}"
    );
}

#[test]
fn stacked_lines_add_up_like_areas() {
    let stacked = format!(
        r#"<c:lineChart><c:grouping val="stacked"/>{}{}<c:axId val="1"/></c:lineChart>"#,
        ser(0, "A", Some("FF0000"), &["Q1", "Q2"], &["0", "10"]),
        ser(1, "B", Some("00FF00"), &["Q1", "Q2"], &["0", "5"]),
    );
    let single = format!(
        r#"<c:lineChart><c:grouping val="standard"/>{}<c:axId val="1"/></c:lineChart>"#,
        ser(0, "T", Some("0000FF"), &["Q1", "Q2"], &["0", "15"])
    );
    // Where the last point of the line drawn in `colour` is.
    let end_y = |items: &[GraphicItem], colour: Rgb| {
        items.iter().find_map(|it| match it {
            GraphicItem::Path {
                segs,
                stroke: Some(c),
                ..
            } if *c == colour => match segs.last() {
                Some(PathSeg::Line(_, y)) => Some(*y),
                _ => None,
            },
            _ => None,
        })
    };
    let top = end_y(
        &chart_items(&space(&stacked), &theme(), 300.0, 200.0),
        Rgb(0, 0xff, 0),
    )
    .expect("stacked line");
    let total = end_y(
        &chart_items(&space(&single), &theme(), 300.0, 200.0),
        Rgb(0, 0, 0xff),
    )
    .expect("single line");
    assert!((top - total).abs() < 1e-3, "stacked {top} vs {total}");
}

#[test]
fn category_numbers_show_in_their_format() {
    // Excel serial days: 45292 is 1 January 2024, 45323 is 1 February 2024.
    let cat = |code: &str| -> Vec<String> {
        let x = format!(
            r#"<c:cat {NS}><c:numRef><c:numCache><c:formatCode>{code}</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>45292</c:v></c:pt><c:pt idx="1"><c:v>45323</c:v></c:pt></c:numCache></c:numRef></c:cat>"#
        );
        labels(
            Some(&crate::xml::parse(x.as_bytes()).unwrap()),
            10,
            false,
            MAX_LABEL,
        )
    };
    assert_eq!(cat("m/d/yyyy"), ["1/1/2024", "2/1/2024"]);
    assert_eq!(cat("d/m/yyyy"), ["1/1/2024", "1/2/2024"]);
    assert_eq!(cat("mmm-yy"), ["Jan-24", "Feb-24"]);
    assert_eq!(cat("yyyy"), ["2024", "2024"]);
    assert_eq!(cat("0.00"), ["45292.00", "45323.00"]);
    let ymd = |v: f64| excel_stamp(v, false).map(|t| (t.y, t.m, t.d));
    assert_eq!(ymd(61.0), Some((1900, 3, 1)));
    assert_eq!(ymd(45292.0), Some((2024, 1, 1)));
}

#[test]
fn category_format_code_length_is_capped() {
    let cat = |code: &str| -> Vec<String> {
        let x = format!(
            r#"<c:cat {NS}><c:numRef><c:numCache><c:formatCode>{code}</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:cat>"#
        );
        labels(
            Some(&crate::xml::parse(x.as_bytes()).unwrap()),
            10,
            false,
            MAX_LABEL,
        )
    };
    let ok = format!("{}0", "x".repeat(254));
    assert!(cat(&ok)[0].starts_with("xxx"));
    let long = format!("{}0", "x".repeat(300));
    assert_eq!(cat(&long), ["5"]);
}

#[test]
fn value_format_code_length_is_capped() {
    let val = |code: &str| -> Option<String> {
        let x = format!(
            r#"<c:val {NS}><c:numRef><c:numCache><c:formatCode>{code}</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val>"#
        );
        numbers(Some(&crate::xml::parse(x.as_bytes()).unwrap()), 10).1
    };
    let ok = format!("{}0", "x".repeat(254));
    assert_eq!(val(&ok), Some(ok.clone()));
    assert_eq!(val(&format!("{}0", "x".repeat(300))), None);
}

#[test]
fn axis_format_code_length_is_capped() {
    let fmt = |code: &str| -> Option<String> {
        let x =
            format!(r#"<c:valAx {NS}><c:numFmt formatCode="{code}" sourceLinked="0"/></c:valAx>"#);
        axis(Some(&crate::xml::parse(x.as_bytes()).unwrap())).fmt
    };
    let ok = format!("{}0", "x".repeat(254));
    assert_eq!(fmt(&ok), Some(ok.clone()));
    assert_eq!(fmt(&format!("{}0", "x".repeat(300))), None);
}

#[test]
fn side_legend_keeps_only_the_entries_that_fit() {
    let sers: String = (0..10)
        .map(|i| ser(i, &format!("S{i}"), Some("FF0000"), &["Q1"], &["1"]))
        .collect();
    let plot = format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{sers}<c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/></c:valAx>"#
    );
    let items = with_legend(&plot, "r", 300.0, 60.0);
    let swatches = items
        .iter()
        .filter(|it| matches!(it, GraphicItem::Shape { rect, .. } if rect[2] == 7.0))
        .count();
    assert!(swatches > 0 && swatches < 10, "{swatches} swatches");
    let bottom = items
        .iter()
        .filter_map(|it| {
            if let GraphicItem::Text { rect, .. } = it {
                Some(rect[1] + rect[3])
            } else {
                None
            }
        })
        .fold(0.0, f32::max);
    assert!(
        bottom <= 60.0,
        "legend text passes the chart's bottom: {bottom}"
    );
}

/// The swatches of a legend: their (x, y).
fn swatches(items: &[GraphicItem]) -> Vec<(f32, f32)> {
    items
        .iter()
        .filter_map(|it| {
            if let GraphicItem::Shape { rect, .. } = it {
                (rect[2] == SWATCH).then_some((rect[0], rect[1]))
            } else {
                None
            }
        })
        .collect()
}

/// A column chart of one category with a series per name.
fn columns(names: &[&str]) -> String {
    let sers: String = names
        .iter()
        .enumerate()
        .map(|(i, n)| ser(i, n, Some("FF0000"), &["Q1"], &["1"]))
        .collect();
    format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{sers}<c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/></c:catAx><c:valAx><c:axId val="2"/></c:valAx>"#
    )
}

#[test]
fn bottom_legend_wraps_into_rows_inside_the_chart() {
    let names: Vec<String> = (0..12).map(|i| format!("Region number {i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let items = with_legend(&columns(&names), "b", 200.0, 200.0);
    let sw = swatches(&items);
    let rows: std::collections::BTreeSet<i32> = sw.iter().map(|(_, y)| *y as i32).collect();
    assert!(
        rows.len() > 1 && rows.len() <= MAX_LEGEND_ROWS,
        "rows {rows:?}"
    );
    assert!(sw.iter().all(|(x, _)| *x >= 0.0 && *x <= 200.0), "{sw:?}");
    for it in &items {
        if let GraphicItem::Text { rect, text, .. } = it {
            assert!(
                rect[0] >= 0.0 && rect[0] + text_w(text, FONT) <= 200.0 + 1e-3,
                "{text:?} at {rect:?}"
            );
        }
    }
}

#[test]
fn long_legend_names_are_cut_to_a_share_of_the_chart() {
    let long = "A very long series name that would push the legend past the left edge of the chart";
    let items = with_legend(&columns(&[long, "Short"]), "r", 200.0, 150.0);
    assert!(
        swatches(&items).iter().all(|(x, _)| *x >= 0.0),
        "{:?}",
        swatches(&items)
    );
    let cut = items.iter().find_map(|it| match it {
        GraphicItem::Text { text, rect, .. } if text.ends_with('…') => {
            Some((text.clone(), rect[2]))
        }
        _ => None,
    });
    let (text, w) = cut.expect("the long name is cut");
    assert!(
        text_w(&text, FONT) <= 200.0 * LEGEND_SHARE && w <= 200.0 * LEGEND_SHARE + 2.0,
        "{text:?} {w}"
    );
}

#[test]
fn scatter_dates_show_as_dates() {
    let pts = |vals: &[&str]| -> String {
        vals.iter()
            .enumerate()
            .map(|(k, v)| format!(r#"<c:pt idx="{k}"><c:v>{v}</c:v></c:pt>"#))
            .collect()
    };
    let plot = format!(
        r#"<c:scatterChart><c:ser><c:idx val="0"/><c:xVal><c:numRef><c:numCache><c:formatCode>m/d/yyyy</c:formatCode><c:ptCount val="3"/>{}</c:numCache></c:numRef></c:xVal><c:yVal><c:numRef><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/>{}</c:numCache></c:numRef></c:yVal></c:ser><c:axId val="1"/><c:axId val="2"/></c:scatterChart><c:valAx><c:axId val="1"/><c:axPos val="b"/></c:valAx><c:valAx><c:axId val="2"/><c:axPos val="l"/></c:valAx>"#,
        pts(&["45292", "45323", "45352"]),
        pts(&["1", "2", "3"])
    );
    let items = chart_items(&space(&plot), &theme(), 300.0, 200.0);
    let texts: Vec<&str> = items
        .iter()
        .filter_map(|it| {
            if let GraphicItem::Text { text, .. } = it {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect();
    assert!(texts.iter().any(|t| t.ends_with("/2024")), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t.starts_with("45")),
        "serials shown: {texts:?}"
    );
}

#[test]
fn date1904_counts_from_1904() {
    assert_eq!(category_text(0.0, "m/d/yyyy", 1.0, true), "1/1/1904");
    assert_eq!(category_text(1462.0, "m/d/yyyy", 1.0, false), "1/1/1904");
    let x = format!(
        r#"<c:chartSpace {NS}><c:date1904 val="1"/><c:chart><c:plotArea><c:lineChart><c:ser><c:cat><c:numRef><c:numCache><c:formatCode>yyyy-mm-dd</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>366</c:v></c:pt></c:numCache></c:numRef></c:cat><c:val><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:val></c:ser></c:lineChart><c:catAx/><c:valAx/></c:plotArea></c:chart></c:chartSpace>"#
    );
    let chart = Chart::parse(&crate::xml::parse(x.as_bytes()).unwrap(), &theme()).expect("chart");
    assert_eq!(chart.cats, ["1905-01-01"]);
}
