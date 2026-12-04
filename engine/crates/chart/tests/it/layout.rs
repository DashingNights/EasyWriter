//! Where each part goes, with every character half an em wide (`Fixed`). The expected numbers are worked out by hand from the
//! design's constants ("The look" and "Scale") for shadcn's sample at Excel's
//! default size, 360 by 216 pt:
//!
//! - padding 18 (a tenth of 216 is past the 18 pt most), so the room is 18..342 by 18..198;
//! - the title's line is 12 x 1.21 = 14.52 and the description's 10.5 x 1.21 = 12.705, 4.5 apart, then the padding: the room
//!   starts at 18 + 14.52 + 4.5 + 12.705 + 18 = 67.725;
//! - the legend's line is 9 x 1.21 = 10.89, 9 above it: the room ends at 198 - 10.89 - 9 = 178.11;
//! - the axis text under the plot takes 10.89 + 7.5 = 18.39, so the plot ends at 159.72, and starts half a line under the
//!   room's top, at 73.17.

use kurbo::{PathEl, Point, Rect, Shape, Size};
use ew_chart::{
    Anchor, Axis, Chart, Grouping, Ink, Kind, Labels, Layout, Legend, Mark, Markers, Series,
    TextMark, Ticks, Turn, layout,
};

use crate::Fixed;

const SIZE: Size = Size::new(360.0, 216.0);

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn assert_rect(r: Rect, want: (f64, f64, f64, f64), what: &str) {
    assert!(
        near(r.x0, want.0) && near(r.y0, want.1) && near(r.x1, want.2) && near(r.y1, want.3),
        "{what}: {r:?}, want {want:?}"
    );
}

fn laid(chart: &Chart) -> Layout {
    layout(chart, SIZE, &Fixed)
}

/// The shapes filled in palette entry `n`, in order.
fn filled(l: &Layout, n: usize) -> Vec<&kurbo::BezPath> {
    l.marks
        .iter()
        .filter_map(|m| match m {
            Mark::Shape {
                path,
                fill: Some(f),
                ..
            } if f.ink == Ink::Color(n) => Some(path),
            _ => None,
        })
        .collect()
}

fn texts(l: &Layout) -> Vec<&TextMark> {
    l.marks
        .iter()
        .filter_map(|m| match m {
            Mark::Text(t) => Some(t),
            _ => None,
        })
        .collect()
}

fn text<'a>(l: &'a Layout, s: &str) -> &'a TextMark {
    texts(l)
        .into_iter()
        .find(|t| t.text == s)
        .unwrap_or_else(|| panic!("no text {s:?}"))
}

fn grid_lines(l: &Layout) -> usize {
    l.marks
        .iter()
        .filter(|m| matches!(m, Mark::Shape { edge: Some(e), .. } if e.ink == Ink::Grid))
        .count()
}

/// The sample's value 186 on the clustered column's axis (0 to 400 over the plot's 86.55 pt).
const AT_186: f64 = 159.72 - 186.0 / 400.0 * 86.55;

#[test]
fn a_clustered_column_has_its_plot_ticks_bars_labels_and_legend_where_the_design_puts_them() {
    let l = laid(&Chart::sample(Kind::Column(Grouping::Standard)));
    // The value labels' widest is "400", 13.5, then 7.5 to the plot.
    assert_rect(l.plot, (39.0, 73.17, 342.0, 159.72), "plot");
    // 91.995 pt of axis has room for four intervals; 305 in four is 76.25, raised to 100.
    assert_eq!(
        l.ticks,
        Some(Ticks {
            min: 0.0,
            max: 400.0,
            step: 100.0
        })
    );
    assert_eq!(grid_lines(&l), 5, "a grid line a tick");
    // Bands of 303 / 6 = 50.5, a tenth empty each side: a cluster of 40.4 holds two bars of (40.4 - 3) / 2 = 18.7.
    let desktop = filled(&l, 0);
    let mobile = filled(&l, 1);
    assert_eq!(
        (desktop.len(), mobile.len()),
        (6 + 1, 6 + 1),
        "six bars and a legend dot each"
    );
    assert_rect(
        desktop[0].bounding_box(),
        (44.05, AT_186, 62.75, 159.72),
        "January's Desktop",
    );
    assert_rect(
        mobile[0].bounding_box(),
        (65.75, 159.72 - 80.0 / 400.0 * 86.55, 84.45, 159.72),
        "January's Mobile",
    );
    // A clustered bar is rounded on all four corners: a point 0.2 pt in from a corner is outside it.
    assert!(
        !desktop[0].contains(Point::new(44.25, AT_186 + 0.2)),
        "top corner"
    );
    assert!(
        !desktop[0].contains(Point::new(44.25, 159.52)),
        "bottom corner"
    );
    // The category names under the middle of each band, 7.5 under the plot.
    let jan = text(&l, "January");
    assert!(
        near(jan.x, 64.25)
            && near(jan.baseline, 159.72 + 7.5 + 9.0 * 0.97)
            && jan.anchor == Anchor::Middle,
        "{jan:?}"
    );
    assert_eq!(
        texts(&l)
            .iter()
            .filter(|t| ew_chart::MONTHS.contains(&t.text.as_str()))
            .count(),
        6,
        "every month shows"
    );
    // The value labels end 7.5 left of the plot, each line centred on its tick.
    let top = text(&l, "400");
    assert!(
        near(top.x, 31.5)
            && near(top.baseline, 73.17 + 9.0 * (0.97 - 0.605))
            && top.anchor == Anchor::End,
        "{top:?}"
    );
    assert_eq!(top.ink, Ink::Muted, "axis text is muted");
    // The title at the top left, the description under it.
    let title = text(&l, "Clustered Column");
    assert!(
        near(title.x, 18.0) && near(title.baseline, 18.0 + 12.0 * 0.97) && title.ink == Ink::Text,
        "{title:?}"
    );
    let description = text(&l, "January to June");
    assert!(
        near(description.baseline, 37.02 + 10.5 * 0.97) && description.ink == Ink::Muted,
        "{description:?}"
    );
    // The legend centred under the plot: Desktop (42 with its dot) and Mobile (37.5), 12 apart, 91.5 in all.
    assert_rect(
        desktop[6].bounding_box(),
        (134.25, 189.555, 140.25, 195.555),
        "Desktop's dot",
    );
    let name = text(&l, "Desktop");
    assert!(
        near(name.x, 144.75) && near(name.baseline, 187.11 + 9.0 * 0.97) && name.ink == Ink::Text,
        "{name:?}"
    );
}

#[test]
fn a_stack_rounds_only_its_two_ends() {
    let l = laid(&Chart::sample(Kind::Column(Grouping::Stacked)));
    // 505 at most in four intervals: 126.25 raised to 200.
    assert_eq!(
        l.ticks,
        Some(Ticks {
            min: 0.0,
            max: 600.0,
            step: 200.0
        })
    );
    let desktop = filled(&l, 0)[0].clone();
    let mobile = filled(&l, 1)[0].clone();
    let (d, m) = (desktop.bounding_box(), mobile.bounding_box());
    // One bar a band, the whole cluster's 40.4 wide; Mobile sits on Desktop.
    assert_rect(
        d,
        (44.05, 159.72 - 186.0 / 600.0 * 86.55, 84.45, 159.72),
        "Desktop",
    );
    assert!(near(m.y1, d.y0), "Mobile on Desktop: {m:?} {d:?}");
    // Desktop's foot is rounded and its top square; Mobile's top is rounded and its foot square.
    assert!(
        !desktop.contains(Point::new(d.x0 + 0.2, d.y1 - 0.2)),
        "Desktop's foot"
    );
    assert!(
        desktop.contains(Point::new(d.x0 + 0.2, d.y0 + 0.2)),
        "Desktop's top"
    );
    assert!(
        !mobile.contains(Point::new(m.x0 + 0.2, m.y0 + 0.2)),
        "Mobile's top"
    );
    assert!(
        mobile.contains(Point::new(m.x0 + 0.2, m.y1 - 0.2)),
        "Mobile's foot"
    );
}

#[test]
fn a_bar_chart_runs_its_values_to_the_right_with_the_first_category_at_the_top() {
    let l = laid(&Chart::sample(Kind::Bar(Grouping::Standard)));
    // The names' widest is "February", 36; the last tick's label, "400", hangs 6.75 past the plot.
    assert_rect(l.plot, (61.5, 67.725, 335.25, 159.72), "plot");
    // 324 pt of axis has room for five intervals; 61 raised to 100.
    assert_eq!(
        l.ticks,
        Some(Ticks {
            min: 0.0,
            max: 400.0,
            step: 100.0
        })
    );
    // Bands of 91.995 / 6 = 15.3325; January's Desktop bar is the first of its cluster, at the top.
    let jan = filled(&l, 0)[0].bounding_box();
    assert_rect(
        jan,
        (61.5, 69.25825, 61.5 + 186.0 / 400.0 * 273.75, 73.89125),
        "January's Desktop",
    );
    let name = text(&l, "January");
    assert!(near(name.x, 54.0) && name.anchor == Anchor::End, "{name:?}");
    assert!(
        name.baseline < text(&l, "June").baseline,
        "January above June"
    );
    // The grid runs up and down, along the value axis.
    let grid = l.marks.iter().find_map(|m| match m {
        Mark::Shape {
            path,
            edge: Some(e),
            ..
        } if e.ink == Ink::Grid => Some(path.bounding_box()),
        _ => None,
    });
    assert!(
        grid.is_some_and(|g| g.width() < 1e-9 && near(g.height(), 159.72 - 67.725)),
        "{grid:?}"
    );
}

#[test]
fn a_percent_stack_labels_its_axis_in_percent() {
    let l = laid(&Chart::sample(Kind::Bar(Grouping::Percent)));
    assert_eq!(
        l.ticks,
        Some(Ticks {
            min: 0.0,
            max: 1.0,
            step: 0.2
        })
    );
    for label in ["0%", "20%", "40%", "60%", "80%", "100%"] {
        text(&l, label);
    }
    // January: Desktop 186 of 266 of the axis.
    let d = filled(&l, 0)[0].bounding_box();
    let m = filled(&l, 1)[0].bounding_box();
    assert!(near(d.width(), 186.0 / 266.0 * l.plot.width()), "{d:?}");
    assert!(
        near(m.x1, l.plot.x1),
        "a percent stack fills the plot: {m:?}"
    );
}

#[test]
fn a_line_passes_through_its_points_from_edge_to_edge_and_a_blank_breaks_it() {
    let l = laid(&Chart::sample(Kind::Line(Markers::Hidden)));
    assert_rect(l.plot, (39.0, 73.17, 342.0, 159.72), "plot");
    let line = l
        .marks
        .iter()
        .find_map(|m| match m {
            Mark::Shape {
                path,
                edge: Some(e),
                fill: None,
            } if e.ink == Ink::Color(0) => Some(path),
            _ => None,
        })
        .expect("Desktop's line");
    let els = line.elements();
    // From 9 pt inside the plot's left edge to 9 inside its right, through each point.
    let PathEl::MoveTo(start) = els[0] else {
        panic!("a move")
    };
    assert!(near(start.x, 48.0) && near(start.y, AT_186), "{start:?}");
    let PathEl::CurveTo(_, _, end) = els[els.len() - 1] else {
        panic!("a curve")
    };
    assert!(
        near(end.x, 333.0) && near(end.y, 159.72 - 214.0 / 400.0 * 86.55),
        "{end:?}"
    );
    assert!(
        filled(&l, 0).len() == 1,
        "no markers, only the legend's dot"
    );
    assert!(near(text(&l, "January").x, 48.0), "January under its point");

    let mut chart = Chart::sample(Kind::Line(Markers::Shown));
    chart.series = vec![Series {
        name: "A".to_string(),
        values: vec![Some(1.0), None, Some(2.0), Some(3.0)],
        ..Series::default()
    }];
    let l = laid(&chart);
    let lines = l
        .marks
        .iter()
        .filter(|m| {
            matches!(
                m,
                Mark::Shape {
                    fill: None,
                    edge: Some(_),
                    ..
                }
            ) && !is_grid(m)
        })
        .count();
    assert_eq!(lines, 1, "the run after the blank");
    assert_eq!(
        filled(&l, 0).len(),
        3 + 1,
        "a marker a value and the legend's dot"
    );
}

fn is_grid(m: &Mark) -> bool {
    matches!(m, Mark::Shape { edge: Some(e), .. } if e.ink == Ink::Grid)
}

#[test]
fn a_stacked_area_fills_from_the_area_under_it() {
    let l = laid(&Chart::sample(Kind::Area(Grouping::Stacked)));
    assert_eq!(
        l.ticks,
        Some(Ticks {
            min: 0.0,
            max: 600.0,
            step: 200.0
        })
    );
    let at = |v: f64| 159.72 - v / 600.0 * 86.55;
    let desktop = filled(&l, 0)[0];
    let mobile = filled(&l, 1)[0];
    // Half a point right of January: Desktop's area up to 186, Mobile's from 186 to 266.
    let low = Point::new(48.5, at(100.0));
    let high = Point::new(48.5, at(226.0));
    assert!(
        desktop.contains(low) && !mobile.contains(low),
        "under 186 is Desktop's"
    );
    assert!(
        mobile.contains(high) && !desktop.contains(high),
        "from 186 to 266 is Mobile's"
    );
    let alpha = l.marks.iter().find_map(|m| match m {
        Mark::Shape { fill: Some(f), .. } if f.ink == Ink::Color(0) => Some(f.alpha),
        _ => None,
    });
    assert_eq!(alpha, Some(0.4), "fillOpacity 0.4");
}

#[test]
fn a_pie_starts_at_twelve_and_runs_clockwise_and_a_doughnut_has_a_hole() {
    let l = laid(&Chart::sample(Kind::Pie));
    assert_eq!(l.ticks, None);
    // The room is 18..342 by 67.725..178.11 (the six months fit one legend row): the circle is its height across.
    let c = Point::new(180.0, (67.725 + 178.11) / 2.0);
    assert_rect(
        l.plot,
        (c.x - 55.1925, 67.725, c.x + 55.1925, 178.11),
        "plot",
    );
    let jan = filled(&l, 0)[0];
    let jun = filled(&l, 5)[0];
    let at = |a: f64, r: f64| Point::new(c.x + r * a.sin(), c.y - r * a.cos());
    assert!(
        jan.contains(at(0.05, 30.0)) && !jan.contains(at(-0.05, 30.0)),
        "January starts at twelve, clockwise"
    );
    assert!(jun.contains(at(-0.05, 30.0)), "June ends at twelve");
    // January is 186 of 1,224.
    let end = 186.0 / 1224.0 * std::f64::consts::TAU;
    assert!(
        jan.contains(at(end - 0.05, 30.0)) && !jan.contains(at(end + 0.05, 30.0)),
        "January's sweep"
    );

    let l = laid(&Chart::sample(Kind::Doughnut));
    let slices: Vec<&kurbo::BezPath> = (0..6)
        .flat_map(|n| filled(&l, n).into_iter().take(1))
        .collect();
    assert!(
        slices.iter().all(|s| !s.contains(at(0.3, 30.0))),
        "the hole is 60% of 55.19"
    );
    assert!(slices.iter().any(|s| s.contains(at(0.3, 40.0))), "the ring");
}

#[test]
fn a_radar_has_its_first_spoke_up_and_its_names_outside() {
    let l = laid(&Chart::sample(Kind::Radar));
    let c = l.plot.center();
    let jan = text(&l, "January");
    assert!(
        near(jan.x, c.x) && jan.anchor == Anchor::Middle && jan.baseline < l.plot.y0,
        "{jan:?}"
    );
    let apr = text(&l, "April");
    assert!(near(apr.x, c.x) && apr.baseline > l.plot.y1, "{apr:?}");
    assert_eq!(
        text(&l, "February").anchor,
        Anchor::Start,
        "right of its spoke"
    );
    assert_eq!(text(&l, "June").anchor, Anchor::End, "left of its spoke");
    // Two series: each filled at 0.3 with an edge.
    let fills: Vec<f32> = l
        .marks
        .iter()
        .filter_map(|m| match m {
            Mark::Shape {
                fill: Some(f),
                edge: Some(_),
                ..
            } if matches!(f.ink, Ink::Color(_)) => Some(f.alpha),
            _ => None,
        })
        .collect();
    assert_eq!(fills, vec![0.3, 0.3]);
}

#[test]
fn a_scatter_without_x_values_plots_its_points_at_one_two_three() {
    let mut chart = Chart::sample(Kind::Scatter);
    chart.series[0].x_values = None;
    chart.series[0].values = vec![Some(5.0), Some(1.0), Some(3.0)];
    let l = laid(&chart);
    let dots: Vec<Point> = filled(&l, 0)
        .iter()
        .map(|p| p.bounding_box().center())
        .take(3)
        .collect();
    assert!(
        near(dots[1].x - dots[0].x, dots[2].x - dots[1].x),
        "equally apart: {dots:?}"
    );
    assert!(
        dots[0].y < dots[2].y && dots[2].y < dots[1].y,
        "5 above 3 above 1: {dots:?}"
    );
}

#[test]
fn a_value_axis_title_is_turned_up_on_the_left_and_moves_the_plot() {
    let mut chart = Chart::sample(Kind::Column(Grouping::Standard));
    chart.axes.value = Axis {
        title: Some("Visitors".to_string()),
        ..Axis::default()
    };
    let l = laid(&chart);
    let t = text(&l, "Visitors");
    assert_eq!((t.turn, t.anchor), (Turn::Up, Anchor::Middle));
    assert!(
        near(t.x, 18.0 + 9.0 * 0.97) && near(t.baseline, (67.725 + 178.11) / 2.0),
        "{t:?}"
    );
    // The title's line and 7.5 come off the room: 18 + 10.89 + 7.5 + 13.5 + 7.5.
    assert!(near(l.plot.x0, 57.39), "{:?}", l.plot);
}

#[test]
fn a_legend_on_the_right_takes_its_widest_entry_from_the_room() {
    let mut chart = Chart::sample(Kind::Column(Grouping::Standard));
    chart.legend = Legend::Right;
    let l = laid(&chart);
    // Desktop is 42 wide with its dot, 9 from the plot.
    assert!(near(l.plot.x1, 342.0 - 42.0 - 9.0), "{:?}", l.plot);
    // The two entries centred in the room's height, 18..198 less the head, 67.725..198.
    let dot = filled(&l, 0)[6].bounding_box();
    assert_rect(dot, (300.0, 124.4175, 306.0, 130.4175), "Desktop's dot");
    let mut hidden = Chart::sample(Kind::Column(Grouping::Standard));
    hidden.legend = Legend::Hidden;
    let l = laid(&hidden);
    assert!(near(l.plot.y1, 198.0 - 18.39), "no legend: {:?}", l.plot);
}

#[test]
fn data_labels_sit_past_a_bars_end_or_inside_a_stacked_segment() {
    let mut chart = Chart::sample(Kind::Column(Grouping::Standard));
    chart.labels = Labels::Values;
    let l = laid(&chart);
    let t = text(&l, "186");
    assert!(
        near(t.x, 53.4) && near(t.baseline, AT_186 - 4.5 - 9.0 * 0.24) && t.ink == Ink::Text,
        "{t:?}"
    );
    let mut chart = Chart::sample(Kind::Column(Grouping::Stacked));
    chart.labels = Labels::Values;
    let l = laid(&chart);
    let t = text(&l, "186");
    assert_eq!(
        (t.ink, t.anchor),
        (Ink::Card, Anchor::Middle),
        "inside, in the card colour"
    );
    // April's Desktop segment, 73 of 600 over 86.55, is 10.53 tall: less than a line, so no label.
    assert!(
        texts(&l).iter().all(|t| t.text != "73"),
        "a label that does not fit is left out"
    );
}

#[test]
fn crowded_category_names_show_every_fifth_and_a_long_title_is_cut() {
    let chart = Chart {
        kind: Kind::Column(Grouping::Standard),
        series: vec![Series {
            name: "S".to_string(),
            values: vec![Some(1.0); 24],
            ..Series::default()
        }],
        categories: (1..=24).map(|i| format!("Category {i:02}")).collect(),
        title: Some("x".repeat(100)),
        legend: Legend::Hidden,
        ..Chart::default()
    };
    let l = laid(&chart);
    // The room is 50.52..198 (a title alone, no legend), 129.09 pt of axis, five intervals: ticks 0 to 1 by 0.2. "0.0" is
    // 13.5 wide, so the plot is 39..342 and a band 303 / 24 = 12.625; a name is 49.5 wide, 4.5 apart: every
    // ceil(54 / 12.625) = 5th shows.
    assert_eq!(
        l.ticks,
        Some(Ticks {
            min: 0.0,
            max: 1.0,
            step: 0.2
        })
    );
    assert!(near(l.plot.x0, 39.0), "{:?}", l.plot);
    let shown: Vec<&str> = texts(&l)
        .iter()
        .filter(|t| t.text.starts_with("Category"))
        .map(|t| t.text.as_str())
        .collect();
    assert_eq!(
        shown,
        vec![
            "Category 01",
            "Category 06",
            "Category 11",
            "Category 16",
            "Category 21"
        ]
    );
    // 324 pt of 6 pt characters: 53 and the ellipsis.
    let title = &texts(&l)
        .into_iter()
        .find(|t| t.font.size == 12.0)
        .expect("the title")
        .text;
    assert_eq!(
        (title.chars().count(), title.ends_with('\u{2026}')),
        (54, true),
        "{title}"
    );
}

#[test]
fn any_size_and_any_data_lay_out_without_a_mark_outside_the_card() {
    let empty = Chart::default();
    let l = layout(&empty, SIZE, &Fixed);
    // No head and no legend: 180 - 18.39 pt of axis, five intervals.
    assert_eq!(
        l.ticks,
        Some(Ticks {
            min: 0.0,
            max: 1.0,
            step: 0.2
        }),
        "no data is 0 to 1"
    );
    for kind in Kind::ALL {
        for size in [Size::new(120.0, 80.0), Size::new(40.0, 30.0), Size::ZERO] {
            let l = layout(&Chart::sample(kind), size, &Fixed);
            // A point's slack for the card's own edge and round ends.
            let card = Rect::from_origin_size((0.0, 0.0), size).inset(1.0);
            for m in &l.marks {
                if let Mark::Shape { path, .. } = m {
                    let b = path.bounding_box();
                    let finite = [b.x0, b.y0, b.x1, b.y1].iter().all(|v| v.is_finite());
                    assert!(finite, "{} at {size:?}: {b:?}", kind.name());
                    if size.width >= 120.0 {
                        assert!(card.contains_rect(b), "{} at {size:?}: {b:?}", kind.name());
                    }
                }
            }
        }
    }
}
