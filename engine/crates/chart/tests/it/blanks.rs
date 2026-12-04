//! Hidden and Empty Cells' empty cells (excel-parity.md CH7 and CH51): a blank breaks a
//! line (Gaps), is drawn as 0 (Zero), or the line joins the points beside it (Connect data points with line).

use kurbo::{PathEl, Size};
use ew_chart::{Blanks, Chart, Ink, Kind, Layout, Legend, Mark, Markers, Series, layout};

use crate::Fixed;

/// A line through 1, 2, a blank, 4 and 5, with nothing around the plot but its axes.
fn line(blanks: Blanks) -> Layout {
    let chart = Chart {
        kind: Kind::Line(Markers::Hidden),
        series: vec![Series {
            name: "Desktop".to_owned(),
            values: vec![Some(1.0), Some(2.0), None, Some(4.0), Some(5.0)],
            ..Series::default()
        }],
        categories: ["a", "b", "c", "d", "e"].map(String::from).to_vec(),
        legend: Legend::Hidden,
        blanks,
        ..Chart::default()
    };
    layout(&chart, Size::new(360.0, 216.0), &Fixed)
}

/// The series' lines, each as the points it passes through.
fn lines(l: &Layout) -> Vec<Vec<(f64, f64)>> {
    l.marks
        .iter()
        .filter_map(|m| match m {
            Mark::Shape {
                path,
                fill: None,
                edge: Some(e),
            } if matches!(e.ink, Ink::Color(_)) => Some(
                path.elements()
                    .iter()
                    .filter_map(|el| match el {
                        PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::CurveTo(_, _, p) => {
                            Some((p.x, p.y))
                        }
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

#[test]
fn a_blank_breaks_a_line_by_default() {
    let l = line(Blanks::default());
    let runs = lines(&l);
    assert_eq!(runs.len(), 2, "two lines, each side of the blank: {runs:?}");
    assert!(
        runs.iter().all(|r| r.len() == 2),
        "each through its two points: {runs:?}"
    );
}

#[test]
fn connect_joins_the_points_beside_a_blank() {
    let l = line(Blanks::Span);
    let runs = lines(&l);
    assert_eq!(runs.len(), 1, "one line: {runs:?}");
    assert_eq!(runs[0].len(), 4, "through the four points: {runs:?}");
    // The line from the second point goes on to the fourth, which stands where the fourth of five points stands.
    let gap = runs[0][2].0 - runs[0][1].0;
    let step = runs[0][1].0 - runs[0][0].0;
    assert!(
        (gap - 2.0 * step).abs() < 1e-9,
        "the blank's place is skipped, not closed up: {runs:?}"
    );
}

#[test]
fn zero_draws_a_blank_as_zero_on_the_plots_floor() {
    let l = line(Blanks::Zero);
    let runs = lines(&l);
    assert_eq!(runs.len(), 1, "one line: {runs:?}");
    assert_eq!(runs[0].len(), 5, "through all five points: {runs:?}");
    let ticks = l.ticks.expect("a line has a value axis");
    assert!(ticks.min == 0.0, "the axis starts at zero: {ticks:?}");
    assert!(
        (runs[0][2].1 - l.plot.y1).abs() < 1e-9,
        "the blank is at 0, the plot's bottom: {runs:?}, plot {:?}",
        l.plot
    );
}
