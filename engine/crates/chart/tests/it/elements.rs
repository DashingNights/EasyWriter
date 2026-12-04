//! Add Chart Element: the axes shown or not, the gridlines of each axis and the axes'
//! number formats, with every character half an em wide (`Fixed`). The numbers are worked out by hand as layout.rs's header works
//! them for shadcn's sample at 360 by 216 pt: the room is 18..342 by 67.725..178.11, and the clustered column's plot is 39..342 by
//! 73.17..159.72 (the value labels' widest, "400", is 13.5, then 7.5; half a line of 10.89 at the top; 10.89 + 7.5 under it). Its
//! ticks are 0 to 400 by 100.

use kurbo::{PathEl, Rect, Size};
use ew_chart::{
    Chart, Codes, Grid, Grouping, Ink, Kind, Layout, Mark, NoFormats, Numbers, layout, layout_with,
};

use crate::Fixed;

const SIZE: Size = Size::new(360.0, 216.0);
const MONTHS: [&str; 6] = ["January", "February", "March", "April", "May", "June"];

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn assert_rect(r: Rect, want: (f64, f64, f64, f64), what: &str) {
    assert!(
        near(r.x0, want.0) && near(r.y0, want.1) && near(r.x1, want.2) && near(r.y1, want.3),
        "{what}: {r:?}, want {want:?}"
    );
}

fn texts(l: &Layout) -> Vec<&str> {
    l.marks
        .iter()
        .filter_map(|m| match m {
            Mark::Text(t) => Some(t.text.as_str()),
            _ => None,
        })
        .collect()
}

/// A gridline: its two ends and its width.
type Line = ((f64, f64), (f64, f64), f64);

/// Each gridline.
fn grid(l: &Layout) -> Vec<Line> {
    l.marks
        .iter()
        .filter_map(|m| match m {
            Mark::Shape {
                path,
                edge: Some(e),
                ..
            } if e.ink == Ink::Grid => {
                let points: Vec<_> = path
                    .elements()
                    .iter()
                    .filter_map(|el| match el {
                        PathEl::MoveTo(p) | PathEl::LineTo(p) => Some((p.x, p.y)),
                        _ => None,
                    })
                    .collect();
                Some((points[0], points[1], e.width))
            }
            _ => None,
        })
        .collect()
}

fn column() -> Chart {
    Chart::sample(Kind::Column(Grouping::Standard))
}

/// Writes a code's name and the value, so a test sees which format reached which label.
struct Tagged;

impl Numbers for Tagged {
    fn format(&self, value: f64, code: &str, _step: f64) -> Option<String> {
        Some(format!("{code}:{value}"))
    }
}

#[test]
fn a_new_chart_has_the_value_axiss_major_gridlines_only_and_both_axes_shown() {
    let chart = Chart::default();
    assert!(chart.axes.category.shown && chart.axes.value.shown);
    assert_eq!(
        chart.gridlines.value,
        Grid {
            major: true,
            minor: false
        }
    );
    assert_eq!(chart.gridlines.category, Grid::default());
    // A chart Super saved before these settings existed reads as a new chart has them.
    let old: Chart = serde_json::from_str(
        r#"{"kind":"pie","axes":{"category":{"title":null},"value":{"title":"Visitors"}}}"#,
    )
    .unwrap();
    assert!(old.axes.category.shown && old.axes.value.shown);
    assert_eq!(old.axes.value.title.as_deref(), Some("Visitors"));
    assert_eq!(old.gridlines, Chart::default().gridlines);
}

#[test]
fn a_hidden_value_axis_gives_its_labels_room_to_the_plot_and_keeps_its_gridlines() {
    let mut chart = column();
    chart.axes.value.shown = false;
    let l = layout(&chart, SIZE, &Fixed);
    // No labels on the left and no half line at the top: the plot starts at the room's corner.
    assert_rect(l.plot, (18.0, 67.725, 342.0, 159.72), "the plot");
    for v in ["0", "100", "200", "300", "400"] {
        assert!(!texts(&l).contains(&v), "no label {v}");
    }
    let lines = grid(&l);
    assert_eq!(lines.len(), 5, "a gridline at each tick: {lines:?}");
    assert!(
        near(lines[0].0.1, 159.72) && near(lines[4].0.1, 67.725),
        "{lines:?}"
    );
    assert!(texts(&l).contains(&"January"), "the categories stay");
}

#[test]
fn a_hidden_category_axis_gives_its_names_room_to_the_plot() {
    let mut chart = column();
    chart.axes.category.shown = false;
    let l = layout(&chart, SIZE, &Fixed);
    // Nothing under the plot: it ends at the room's bottom, the legend's 9 pt above it.
    assert_rect(l.plot, (39.0, 73.17, 342.0, 178.11), "the plot");
    for m in MONTHS {
        assert!(!texts(&l).contains(&m), "no category {m}");
    }
    assert!(texts(&l).contains(&"400"), "the values stay");
}

#[test]
fn minor_gridlines_are_a_fifth_of_a_step_apart_and_half_as_wide() {
    let mut chart = column();
    chart.gridlines.value.minor = true;
    let l = layout(&chart, SIZE, &Fixed);
    let lines = grid(&l);
    let (minor, major): (Vec<&Line>, Vec<&Line>) = lines.iter().partition(|g| near(g.2, 0.375));
    assert_eq!(major.len(), 5);
    assert!(major.iter().all(|g| near(g.2, 0.75)));
    // Four between each two of the five ticks: at 20, 40, 60 and 80 of the first 100 (86.55 pt for 400).
    assert_eq!(minor.len(), 16);
    let at = |v: f64| 159.72 - v / 400.0 * 86.55;
    for (g, v) in minor.iter().zip([20.0, 40.0, 60.0, 80.0, 120.0]) {
        assert!(
            near(g.0.1, at(v)) && near(g.0.0, 39.0) && near(g.1.0, 342.0),
            "{g:?} at {v}"
        );
    }
    // Only minor ones: the major lines go.
    chart.gridlines.value.major = false;
    assert_eq!(grid(&layout(&chart, SIZE, &Fixed)).len(), 16);
}

#[test]
fn a_category_axiss_gridlines_run_at_the_bands_edges_and_through_their_middles() {
    let mut chart = column();
    chart.gridlines = ew_chart::Gridlines {
        category: Grid {
            major: true,
            minor: true,
        },
        value: Grid::default(),
    };
    let l = layout(&chart, SIZE, &Fixed);
    let lines = grid(&l);
    // Six bands of 303 / 6 = 50.5 from 39: seven edges (major) and six middles (minor), each from the plot's top to its bottom.
    let (minor, major): (Vec<&Line>, Vec<&Line>) = lines.iter().partition(|g| near(g.2, 0.375));
    assert_eq!((major.len(), minor.len()), (7, 6), "{lines:?}");
    for (j, g) in major.iter().enumerate() {
        let x = 39.0 + 50.5 * j as f64;
        assert!(
            near(g.0.0, x) && near(g.1.0, x) && near(g.0.1, 73.17) && near(g.1.1, 159.72),
            "{g:?}"
        );
    }
    for (j, g) in minor.iter().enumerate() {
        assert!(near(g.0.0, 39.0 + 50.5 * (j as f64 + 0.5)), "{g:?}");
    }
}

#[test]
fn a_bar_charts_value_axis_runs_across_so_its_gridlines_are_upright() {
    assert!(Kind::Bar(Grouping::Stacked).values_across());
    assert!(!Kind::Column(Grouping::Standard).values_across() && !Kind::Scatter.values_across());
    assert!(!Kind::Pie.has_axes() && !Kind::Doughnut.has_axes() && Kind::Radar.has_axes());
    let mut chart = Chart::sample(Kind::Bar(Grouping::Standard));
    chart.gridlines.category.major = true;
    let l = layout(&chart, SIZE, &Fixed);
    let (upright, level): (Vec<_>, Vec<_>) = grid(&l).into_iter().partition(|g| near(g.0.0, g.1.0));
    assert_eq!(upright.len(), 5, "the value axis's, one at each tick");
    assert_eq!(
        level.len(),
        7,
        "the category axis's, at the six bands' edges"
    );
}

#[test]
fn an_axis_writes_its_labels_in_its_chosen_format_else_its_sources() {
    let mut chart = column();
    // Linked to the source: the first value cell's format.
    chart.axes.value.source_format = Some("0.0".to_owned());
    let l = layout_with(&chart, SIZE, &Fixed, &Tagged);
    assert!(texts(&l).contains(&"0.0:400"), "{:?}", texts(&l));
    // A chosen format wins over the source's, and "400" written "#,##0:400" is 9 characters (40.5 pt) wide.
    chart.axes.value.format = Some("#,##0".to_owned());
    let l = layout_with(&chart, SIZE, &Fixed, &Tagged);
    assert!(texts(&l).contains(&"#,##0:400"), "{:?}", texts(&l));
    assert!(near(l.plot.x0, 18.0 + 40.5 + 7.5), "{:?}", l.plot);
    // General, or a host that knows no codes, writes them as the chart writes numbers.
    chart.axes.value.format = Some("General".to_owned());
    chart.axes.value.source_format = None;
    assert!(texts(&layout_with(&chart, SIZE, &Fixed, &Tagged)).contains(&"400"));
    chart.axes.value.format = Some("#,##0".to_owned());
    assert!(texts(&layout_with(&chart, SIZE, &Fixed, &NoFormats)).contains(&"400"));
}

#[test]
fn a_percent_charts_linked_axis_shows_percentages_and_a_chosen_format_is_its_own() {
    let mut chart = Chart::sample(Kind::Column(Grouping::Percent));
    chart.axes.value.source_format = Some("0".to_owned());
    let l = layout_with(&chart, SIZE, &Fixed, &Tagged);
    assert!(texts(&l).contains(&"100%"), "{:?}", texts(&l));
    chart.axes.value.format = Some("0.0%".to_owned());
    let l = layout_with(&chart, SIZE, &Fixed, &Tagged);
    assert!(texts(&l).contains(&"0.0%:1"), "{:?}", texts(&l));
}

/// A 100 % stacked column pasted into a document keeps its axis linked to the table's format (docs/plans/charts/one-model.md, "A
/// chart in a document and in a workbook"): sanitized, it still draws its value axis in percentages, not as "#,##0" shares.
#[test]
fn a_documents_percent_chart_sanitized_still_shows_percentages() {
    let mut chart = Chart::sample(Kind::Column(Grouping::Percent));
    chart.axes.value.source_format = Some("#,##0".to_owned());
    chart.sanitize();
    let l = layout_with(&chart, SIZE, &Fixed, &Codes);
    assert!(texts(&l).contains(&"100%"), "{:?}", texts(&l));
}

/// A document's chart writes its labels through `Codes` (docs/plans/charts/one-model.md, "Settled after the review",
/// numfmt-dates): Excel's serial days 45292 and 45323 are 1 January and 1 February 2024 (the Word reader's
/// category_numbers_show_in_their_format reads the same two), and a code the formatter cannot read leaves the number to the chart.
#[test]
fn codes_write_dates_and_placeholders_and_refuse_what_they_cannot_read() {
    assert_eq!(
        Codes.format(45292.0, "m/d/yyyy", 1.0).as_deref(),
        Some("1/1/2024")
    );
    assert_eq!(
        Codes.format(45323.0, "m/d/yyyy", 1.0).as_deref(),
        Some("2/1/2024")
    );
    assert_eq!(Codes.format(2.0, "0.0", 1.0).as_deref(), Some("2.0"));
    assert_eq!(Codes.format(1234.56, "0.0", 1.0).as_deref(), Some("1234.6"));
    for code in ["General", "# ?/?", "@", ""] {
        assert_eq!(Codes.format(5.0, code, 1.0), None, "{code:?}");
    }
}

/// A tick is 0 only when it is a hair off 0 for its axis's step: an axis of 1e-10 steps writes 2e-10 as itself, and one of
/// 0.1 steps writes 0.1 + 0.2 - 0.3 (5.55e-17) as 0.
#[test]
fn codes_snap_to_0_by_the_axiss_step() {
    assert_eq!(
        Codes.format(2e-10, "0.00E+00", 1e-10).as_deref(),
        Some("2.00E-10")
    );
    assert_eq!(
        Codes.format(0.1 + 0.2 - 0.3, "0.00E+00", 0.1).as_deref(),
        Some("0.00E+00")
    );
    let mut chart = column();
    for s in &mut chart.series {
        for v in s.values.iter_mut().flatten() {
            *v *= 1e-12;
        }
    }
    chart.axes.value.source_format = Some("0.00E+00".to_owned());
    let l = layout_with(&chart, SIZE, &Fixed, &Codes);
    let ticks: Vec<&str> = texts(&l)
        .into_iter()
        .filter(|t| t.ends_with("E-10"))
        .collect();
    assert!(ticks.len() > 1, "{:?}", texts(&l));
}

#[test]
fn a_scatters_horizontal_axis_hides_its_labels_and_draws_upright_gridlines() {
    let mut chart = Chart::sample(Kind::Scatter);
    chart.legend = ew_chart::Legend::Hidden;
    chart.axes.category.title = None;
    let shown = layout(&chart, SIZE, &Fixed);
    // A text past the tick margin under the plot (the lowest value label is centred on the plot's bottom).
    let under = |l: &Layout| {
        l.marks
            .iter()
            .filter(|m| matches!(m, Mark::Text(t) if t.baseline > l.plot.y1 + 7.5))
            .count()
    };
    assert!(under(&shown) >= 2, "the x labels under the plot");
    chart.axes.category.shown = false;
    chart.gridlines.category.major = true;
    let l = layout(&chart, SIZE, &Fixed);
    assert_eq!(under(&l), 0, "no x labels");
    assert!(
        near(l.plot.y1, 198.0),
        "the labels' room goes to the plot: {:?}",
        l.plot
    );
    let (upright, level): (Vec<_>, Vec<_>) = grid(&l).into_iter().partition(|g| near(g.0.0, g.1.0));
    assert!(upright.len() >= 2, "{upright:?}");
    assert_eq!(
        level.len(),
        l.ticks.unwrap().values().len(),
        "the value axis's at its ticks"
    );
}

#[test]
fn a_radar_draws_its_rings_with_the_value_axiss_gridlines_and_its_names_with_the_category_axis() {
    let mut chart = Chart::sample(Kind::Radar);
    let both = layout(&chart, SIZE, &Fixed);
    chart.gridlines.value.major = false;
    chart.axes.category.shown = false;
    let l = layout(&chart, SIZE, &Fixed);
    assert_eq!(grid(&l).len(), 6, "the six spokes only");
    assert!(grid(&both).len() > 6);
    for m in MONTHS {
        assert!(!texts(&l).contains(&m), "no name {m}");
    }
    // The names' room goes to the circle.
    assert!(l.plot.width() > both.plot.width());
}
