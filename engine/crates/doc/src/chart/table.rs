//! The rules of a chart that owns its table, a document's (docs/plans/charts/one-model.md, "Types" and "A scatter's table"):
//! `categories` is the table's first column, as text, and each series a column of numbers. A scatter's first column is its X
//! column, which every series shares, and `Series::x_values` is derived from it. A workbook never calls these: it reads its cells.

use super::clean_text;
use super::model::{Blanks, Chart, Kind, Series};

/// Most series in a chart.
pub const MAX_SERIES: usize = 255;
/// Most categories (points per series) in a chart.
pub const MAX_POINTS: usize = 4000;
/// Most cells (series × categories) in a chart: what the chart drawing reads at most.
pub const MAX_CELLS: usize = 100_000;
/// Longest title, series name or category label, characters.
pub const MAX_TEXT: usize = 255;

/// A scatter series' x values, or the 1, 2, 3 it is drawn at when it holds none.
type XSet = Vec<Option<f64>>;

impl Chart {
    /// The rules of a chart that owns its table (a document's), in this order. Running it twice changes nothing more.
    /// 1. A scatter with a series that holds x values: each series' x values are its own, or 1, 2, 3 when it holds none.
    ///    When they are not all the X column's numbers, the X column is rebuilt from them: one set becomes the categories, and
    ///    sets that differ are joined, each giving its rows, with a series' values on its own rows and gaps on the others.
    /// 2. The table's caps and text: text cleaned and cut, at most [`MAX_SERIES`] series, [`MAX_POINTS`] rows and
    ///    [`MAX_CELLS`] cells, a value that is not finite a gap, the categories and every series as long as the longest of them;
    ///    the titles, the description and the format codes (each axis's `format` and `source_format`) cut.
    /// 3. `x_values`: for a scatter, every series takes the X column's numbers; for any other kind, None.
    /// 4. `hidden_cells` is false: a document has no hidden cells. `source_format` stays as it is: in a document it is the
    ///    number format of the table's values, and an axis with no `format` stays linked to it.
    ///
    /// Whenever step 1 joins rows or step 2 pads a series of a chart whose blanks are [`Blanks::Zero`], each blank is first
    /// written as 0 and the blanks become [`Blanks::Gap`], so the added rows draw no point at 0.
    pub fn sanitize(&mut self) {
        self.series.truncate(MAX_SERIES);
        self.fold_x_values();
        self.cut_table();
        let x = match self.kind {
            Kind::Scatter => x_column(&self.categories),
            _ => None,
        };
        for s in &mut self.series {
            s.x_values = x.clone();
        }
        self.hidden_cells = false;
    }

    /// The chart in the one form that two charts are compared in: sanitized, and a series whose colour is its own place holds
    /// none. Taking it twice changes nothing more.
    #[must_use]
    pub fn normal(&self) -> Chart {
        let mut chart = self.clone();
        chart.sanitize();
        for (i, s) in chart.series.iter_mut().enumerate() {
            s.color = s.color.filter(|c| *c != i);
        }
        chart
    }

    /// What the chart costs a reader that builds many from one file: a cell for each series and row, and one more for each 16
    /// bytes of its labels, series names and titles, 1 at the least. It bounds the memory a chart's table and text take, so an
    /// importer charges it against its budget. Ask it of a chart in normal form ([`Chart::normal`]).
    #[must_use]
    pub fn cost(&self) -> usize {
        let labels = self.categories.iter().map(String::len);
        let names = self.series.iter().map(|s| s.name.len());
        let titles = [
            &self.title,
            &self.axes.category.title,
            &self.axes.value.title,
        ]
        .into_iter()
        .flatten()
        .map(String::len);
        let text = labels
            .chain(names)
            .chain(titles)
            .fold(0, usize::saturating_add);
        self.series
            .len()
            .saturating_mul(self.points())
            .saturating_add(text / 16)
            .max(1)
    }

    /// Whether the table `sanitize` makes holds every series and every point the chart has: at most [`MAX_SERIES`] series,
    /// [`MAX_POINTS`] rows (the rows step 1 joins counted) and [`MAX_CELLS`] cells. Asked before `sanitize`, which cuts the
    /// rest.
    #[must_use]
    pub fn fits_table(&self) -> bool {
        if self.series.len() > MAX_SERIES {
            return false;
        }
        let rows = match self.x_sets() {
            None => self.points(),
            Some(sets) => match distinct(&sets).0.as_slice() {
                [set] => self.points_beside(set.len()),
                joined => joined.iter().map(|set| set.len()).sum(),
            },
        };
        rows <= MAX_POINTS && self.series.len() * rows <= MAX_CELLS
    }

    /// The table with its rows and columns swapped: each category becomes a series named by its text, and each series a
    /// category named by its series name. The new series take their colours from their places and hold no x values. None for a
    /// scatter, whose first column is its x values. The caller sanitizes.
    #[must_use]
    pub fn switched(&self) -> Option<Chart> {
        if self.kind == Kind::Scatter {
            return None;
        }
        let series = (0..self.points())
            .map(|row| Series {
                name: self.categories.get(row).cloned().unwrap_or_default(),
                values: self
                    .series
                    .iter()
                    .map(|s| s.values.get(row).copied().flatten())
                    .collect(),
                x_values: None,
                color: None,
            })
            .collect();
        let categories = self.series.iter().map(|s| s.name.clone()).collect();
        Some(Chart {
            series,
            categories,
            ..self.clone()
        })
    }

    /// Step 1's x sets, one for each series, when the chart is a scatter with a series that holds x values and the sets are
    /// not all the X column's numbers; None when step 1 changes nothing.
    fn x_sets(&self) -> Option<Vec<XSet>> {
        if self.kind != Kind::Scatter || self.series.iter().all(|s| s.x_values.is_none()) {
            return None;
        }
        let sets: Vec<XSet> = self.series.iter().map(x_set).collect();
        let column = x_column(&self.categories);
        match column {
            Some(column) if sets.iter().all(|set| *set == column) => None,
            _ => Some(sets),
        }
    }

    /// Step 1: the series' x values folded into the X column.
    fn fold_x_values(&mut self) {
        let Some(sets) = self.x_sets() else {
            return;
        };
        let (joined, place) = distinct(&sets);
        if let [set] = joined.as_slice() {
            self.categories = set.iter().map(x_text).collect();
            return;
        }
        let starts: Vec<usize> = joined
            .iter()
            .scan(0, |at, set| {
                let start = *at;
                *at += set.len();
                Some(start)
            })
            .collect();
        // Only the rows and series step 2 keeps are built: a hand-made record can join far more than the table holds.
        let rows = joined
            .iter()
            .map(|set| set.len())
            .sum::<usize>()
            .min(MAX_POINTS);
        self.series.truncate(series_kept(rows));
        if self.blanks == Blanks::Zero {
            self.blanks_as_zero();
        }
        for (s, &p) in self.series.iter_mut().zip(&place) {
            let mut values = vec![None; rows];
            let own = starts[p].min(rows)..(starts[p] + joined[p].len()).min(rows);
            // A value past the end of its own set had no x and was never drawn.
            for (cell, v) in values[own].iter_mut().zip(&s.values) {
                *cell = *v;
            }
            s.values = values;
        }
        self.categories = joined
            .iter()
            .flat_map(|set| set.iter().map(x_text))
            .take(rows)
            .collect();
    }

    /// Step 2: the table's caps and text.
    fn cut_table(&mut self) {
        let rows = self.points().min(MAX_POINTS);
        self.series.truncate(series_kept(rows));
        if self.blanks == Blanks::Zero && self.series.iter().any(|s| s.values.len() < rows) {
            self.blanks_as_zero();
        }
        self.categories.truncate(rows);
        for c in &mut self.categories {
            *c = clean_text(c);
        }
        self.categories.resize(rows, String::new());
        for s in &mut self.series {
            s.name = clean_text(&s.name);
            s.values.truncate(rows);
            for v in &mut s.values {
                *v = v.filter(|x| x.is_finite());
            }
            s.values.resize(rows, None);
        }
        self.title = cleaned(self.title.as_deref());
        self.description = cleaned(self.description.as_deref());
        for axis in [&mut self.axes.category, &mut self.axes.value] {
            axis.title = cleaned(axis.title.as_deref());
            cut_code(&mut axis.format);
            cut_code(&mut axis.source_format);
        }
    }

    /// Each blank value written as 0, and the blanks drawn as gaps from now on: what a chart set to Zero drew, kept before rows or
    /// gaps are added that it never drew.
    fn blanks_as_zero(&mut self) {
        for s in &mut self.series {
            for v in &mut s.values {
                v.get_or_insert(0.0);
            }
        }
        self.blanks = Blanks::Gap;
    }

    /// The rows of a table whose first column is `column` rows long: the longest of it and the series.
    fn points_beside(&self, column: usize) -> usize {
        self.series
            .iter()
            .map(|s| s.values.len())
            .chain([column])
            .max()
            .unwrap_or(0)
    }
}

/// The series a table of `rows` rows keeps: at most [`MAX_SERIES`] and [`MAX_CELLS`] cells, and always one.
fn series_kept(rows: usize) -> usize {
    MAX_CELLS
        .checked_div(rows)
        .unwrap_or(MAX_SERIES)
        .clamp(1, MAX_SERIES)
}

/// A series' x set: its own x values (one that is not finite a gap), or 1, 2, 3, one for each of its values.
fn x_set(s: &Series) -> XSet {
    match &s.x_values {
        Some(x) => x.iter().map(|v| v.filter(|v| v.is_finite())).collect(),
        None => (1..=s.values.len()).map(|i| Some(i as f64)).collect(),
    }
}

/// The distinct sets in series order, and the place among them of each series' set.
fn distinct(sets: &[XSet]) -> (Vec<&XSet>, Vec<usize>) {
    let mut out: Vec<&XSet> = Vec::new();
    let place: Vec<usize> = sets
        .iter()
        .map(|set| {
            out.iter().position(|d| *d == set).unwrap_or_else(|| {
                out.push(set);
                out.len() - 1
            })
        })
        .collect();
    (out, place)
}

/// The X column's numbers: each category trimmed, a blank a gap and a finite number that number (`str::parse`, as a value cell
/// reads). None when any category is other text or none is a number: the scatter then has no x values and is drawn at 1, 2, 3.
fn x_column(categories: &[String]) -> Option<XSet> {
    let mut numbers = false;
    let mut out = Vec::with_capacity(categories.len());
    for c in categories {
        let c = c.trim();
        if c.is_empty() {
            out.push(None);
            continue;
        }
        let v: f64 = c.parse().ok().filter(|v: &f64| v.is_finite())?;
        numbers = true;
        out.push(Some(v));
    }
    numbers.then_some(out)
}

/// An x value as a category: `f64`'s `Display`, which reads back as the same number, or its exponent form when that is too long
/// for a category (1e300); a gap is a blank.
fn x_text(v: &Option<f64>) -> String {
    let Some(v) = v else {
        return String::new();
    };
    let text = v.to_string();
    if text.len() <= MAX_TEXT {
        text
    } else {
        format!("{v:e}")
    }
}

/// A title as chart text, none when it is empty.
fn cleaned(text: Option<&str>) -> Option<String> {
    text.map(clean_text).filter(|t| !t.is_empty())
}

/// A format code cut to [`MAX_TEXT`] characters (Excel's own limit for a code is 255).
fn cut_code(code: &mut Option<String>) {
    if let Some(c) = code.as_mut()
        && c.chars().count() > MAX_TEXT
    {
        *c = c.chars().take(MAX_TEXT).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Axis, DESKTOP, Grouping, MOBILE, MONTHS, Markers};

    fn series(name: &str, values: &[Option<f64>], x: Option<&[f64]>) -> Series {
        Series {
            name: name.to_string(),
            values: values.to_vec(),
            x_values: x.map(|x| x.iter().copied().map(Some).collect()),
            color: None,
        }
    }

    fn scatter(series: Vec<Series>, blanks: Blanks) -> Chart {
        Chart {
            kind: Kind::Scatter,
            series,
            blanks,
            ..Chart::default()
        }
    }

    /// Each series' points as the drawing draws a scatter (ew-chart's `xs` and `scatter`, cartesian.rs:120 and :924): its
    /// own x values or 1, 2, 3, with a blank value 0 when the blanks are Zero (layout.rs's `blanks_as_zero`), and a point only
    /// where both x and y are there.
    fn drawn(chart: &Chart) -> Vec<Vec<(f64, f64)>> {
        chart
            .series
            .iter()
            .map(|s| {
                let xs: XSet = match &s.x_values {
                    Some(x) => x.clone(),
                    None => (1..=s.values.len()).map(|i| Some(i as f64)).collect(),
                };
                let ys = s.values.iter().map(|v| match chart.blanks {
                    Blanks::Zero => Some(v.unwrap_or(0.0)),
                    _ => *v,
                });
                let mut points: Vec<(f64, f64)> = xs
                    .into_iter()
                    .zip(ys)
                    .filter_map(|(x, y)| Some((x?, y?)))
                    .collect();
                points.sort_by(|a, b| a.partial_cmp(b).expect("finite points"));
                points
            })
            .collect()
    }

    fn texts(of: &[&str]) -> Vec<String> {
        of.iter().map(|t| t.to_string()).collect()
    }

    /// `Workbook::chart_with_values` fills the categories, sets each axis's `source_format` from its first cell, keeps a chosen
    /// `format` and keeps `hidden_cells` (sheet/src/chart.rs:675-700, the design's "What the code has today").
    #[test]
    fn a_workbooks_chart_keeps_its_formats_and_shows_no_hidden_cells() {
        let mut chart = Chart::sample(Kind::Column(Grouping::Percent));
        chart.axes.value.source_format = Some("#,##0".to_string());
        chart.axes.category.format = Some("mmm".to_string());
        chart.hidden_cells = true;
        let axes = chart.axes.clone();
        chart.sanitize();
        assert_eq!(chart.axes, axes);
        assert_eq!(chart.axes.value.format, None, "the value axis stays linked");
        assert!(!chart.hidden_cells, "a document has no hidden cells");

        let mut chart = Chart::sample(Kind::Scatter);
        chart.axes.category.source_format = Some("m/d/yyyy".to_string());
        chart.axes.value.source_format = Some("0.0".to_string());
        chart.axes.value.format = Some("0%".to_string());
        chart.hidden_cells = true;
        let axes = chart.axes.clone();
        chart.sanitize();
        assert_eq!(chart.axes, axes);
        assert!(!chart.hidden_cells, "a document has no hidden cells");
    }

    #[test]
    fn the_sample_scatter_folds_desktop_into_its_first_column_once() {
        let mut chart = Chart::sample(Kind::Scatter);
        chart.sanitize();
        assert_eq!(
            chart.categories,
            texts(&["186", "305", "237", "73", "209", "214"])
        );
        let desktop: XSet = DESKTOP.iter().copied().map(Some).collect();
        assert_eq!(chart.series.len(), 1);
        assert_eq!(chart.series[0].name, "Mobile");
        assert_eq!(chart.series[0].x_values.as_ref(), Some(&desktop));
        let mobile: XSet = MOBILE.iter().copied().map(Some).collect();
        assert_eq!(chart.series[0].values, mobile);
        let once = chart.clone();
        chart.sanitize();
        assert_eq!(chart, once, "a second run changes nothing");
    }

    #[test]
    fn a_scatters_new_first_column_is_its_x_values() {
        let mut chart = Chart::sample(Kind::Scatter);
        chart.sanitize();
        // Chart Data's Apply: new categories, and series with no x values.
        chart.categories = texts(&["10", " 20", "", "40", "50", "60"]);
        for s in &mut chart.series {
            s.x_values = None;
        }
        chart.sanitize();
        let want: XSet = vec![
            Some(10.0),
            Some(20.0),
            None,
            Some(40.0),
            Some(50.0),
            Some(60.0),
        ];
        assert_eq!(chart.series[0].x_values.as_ref(), Some(&want));
    }

    #[test]
    fn month_names_give_a_scatter_no_x_values_and_stay() {
        let mut chart = Chart::sample(Kind::Column(Grouping::Standard));
        chart.kind = Kind::Scatter;
        chart.sanitize();
        assert_eq!(chart.categories, texts(&MONTHS));
        assert!(
            chart.series.iter().all(|s| s.x_values.is_none()),
            "drawn at 1, 2, 3"
        );
    }

    #[test]
    fn series_with_different_x_values_join_into_one_column_and_draw_the_same_points() {
        for blanks in [Blanks::Gap, Blanks::Zero] {
            let mut chart = scatter(
                vec![
                    series("A", &[Some(10.0), None, Some(30.0)], Some(&[1.0, 2.0, 3.0])),
                    series("B", &[Some(5.0), Some(7.0)], Some(&[2.0, 4.0])),
                ],
                blanks,
            );
            let before = drawn(&chart);
            chart.sanitize();
            assert_eq!(chart.categories, texts(&["1", "2", "3", "2", "4"]));
            let column: XSet = [1.0, 2.0, 3.0, 2.0, 4.0].map(Some).to_vec();
            assert!(
                chart
                    .series
                    .iter()
                    .all(|s| s.x_values.as_ref() == Some(&column)),
                "{blanks:?}: one X column for every series"
            );
            assert_eq!(drawn(&chart), before, "{blanks:?}");
            assert_eq!(
                chart.blanks,
                Blanks::Gap,
                "the joined rows add no point at 0"
            );
            let once = chart.clone();
            chart.sanitize();
            assert_eq!(chart, once, "{blanks:?}: a second run changes nothing");
        }
    }

    #[test]
    fn a_series_with_no_x_values_beside_one_with_them_keeps_its_1_2_3() {
        let mut chart = scatter(
            vec![
                series(
                    "A",
                    &[Some(1.0), Some(2.0), Some(3.0)],
                    Some(&[5.0, 6.0, 7.0]),
                ),
                series("B", &[Some(4.0), Some(5.0), Some(6.0)], None),
            ],
            Blanks::Gap,
        );
        chart.sanitize();
        assert_eq!(chart.categories, texts(&["5", "6", "7", "1", "2", "3"]));
        assert_eq!(
            chart.series[0].values,
            vec![Some(1.0), Some(2.0), Some(3.0), None, None, None]
        );
        assert_eq!(
            chart.series[1].values,
            vec![None, None, None, Some(4.0), Some(5.0), Some(6.0)]
        );
        assert_eq!(drawn(&chart)[1], vec![(1.0, 4.0), (2.0, 5.0), (3.0, 6.0)]);
    }

    #[test]
    fn joined_rows_count_against_the_table() {
        let of = |count: usize, points: usize| {
            scatter(
                (0..count)
                    .map(|k| {
                        let x: Vec<f64> = (0..points).map(|i| (k * 10_000 + i) as f64).collect();
                        series("S", &vec![Some(1.0); points], Some(&x))
                    })
                    .collect(),
                Blanks::Gap,
            )
        };
        // 4,500 rows of 4,500 values.
        assert!(!of(3, 1_500).fits_table(), "over MAX_POINTS rows");
        // 2,500 rows, 12,500 cells.
        assert!(of(5, 500).fits_table(), "inside every cap");
        let mut chart = of(5, 500);
        chart.sanitize();
        assert_eq!(chart.categories.len(), 2_500);
    }

    /// A joined scatter past the table is cut as step 2 cuts any table: 30 series of 200 points join into 6,000 rows, of which
    /// 4,000 stay, and 100,000 cells keep 25 series, the last five on rows past the cut.
    #[test]
    fn a_joined_scatter_past_the_table_keeps_its_first_rows_and_series() {
        let mut chart = scatter(
            (0..30)
                .map(|k| {
                    let x: Vec<f64> = (0..200).map(|i| (k * 1_000 + i) as f64).collect();
                    series("S", &[Some(k as f64); 200], Some(&x))
                })
                .collect(),
            Blanks::Gap,
        );
        assert!(!chart.fits_table());
        chart.sanitize();
        assert_eq!(chart.categories.len(), MAX_POINTS);
        assert_eq!(chart.categories[0], "0");
        assert_eq!(chart.categories[3_999], "19199");
        assert_eq!(chart.series.len(), 25);
        for (k, s) in chart.series.iter().enumerate() {
            let own = |row: usize| row / 200 == k;
            let want: Vec<Option<f64>> = (0..MAX_POINTS)
                .map(|row| own(row).then_some(k as f64))
                .collect();
            assert_eq!(s.values, want, "series {k}");
        }
        let once = chart.clone();
        chart.sanitize();
        assert_eq!(chart, once, "a second run changes nothing");
    }

    #[test]
    fn a_column_chart_holds_no_x_values() {
        let mut chart = Chart::sample(Kind::Column(Grouping::Standard));
        chart.series[0].x_values = Some(vec![Some(1.0); 6]);
        chart.sanitize();
        assert!(
            chart.series.iter().all(|s| s.x_values.is_none()),
            "{chart:?}"
        );
    }

    /// "Settled after the review", zero-padding: a padded series of a chart set to Zero keeps the 0 it drew at its blank and
    /// draws nothing on the rows it was padded with.
    #[test]
    fn padding_a_zero_chart_writes_its_blanks_as_0_first() {
        let mut chart = Chart {
            kind: Kind::Line(Markers::Hidden),
            categories: texts(&MONTHS),
            series: vec![
                series("A", &[Some(1.0); 6], None),
                series("B", &[Some(1.0), None, Some(3.0)], None),
            ],
            blanks: Blanks::Zero,
            ..Chart::default()
        };
        chart.sanitize();
        assert_eq!(
            chart.series[1].values,
            vec![Some(1.0), Some(0.0), Some(3.0), None, None, None]
        );
        assert_eq!(chart.blanks, Blanks::Gap);
        // A chart with nothing to pad keeps its Zero.
        let mut full = Chart::sample(Kind::Line(Markers::Hidden));
        full.blanks = Blanks::Zero;
        full.series[0].values[2] = None;
        full.sanitize();
        assert_eq!(full.blanks, Blanks::Zero);
        assert_eq!(full.series[0].values[2], None);
    }

    #[test]
    fn titles_and_format_codes_are_cut() {
        let mut chart = Chart::sample(Kind::Column(Grouping::Standard));
        chart.title = Some("  ".to_string());
        chart.description = Some(format!("{}\n", "d".repeat(300)));
        chart.axes.value = Axis {
            title: Some("\tUnits".to_string()),
            format: Some("0".repeat(300)),
            source_format: Some("#".repeat(300)),
            ..Axis::default()
        };
        chart.sanitize();
        assert_eq!(chart.title, None);
        assert_eq!(chart.description, Some("d".repeat(MAX_TEXT)));
        assert_eq!(chart.axes.value.title.as_deref(), Some("Units"));
        assert_eq!(chart.axes.value.format, Some("0".repeat(MAX_TEXT)));
        assert_eq!(chart.axes.value.source_format, Some("#".repeat(MAX_TEXT)));
    }

    #[test]
    fn a_series_in_its_own_places_colour_has_none_in_normal_form() {
        let mut chart = Chart::sample(Kind::Column(Grouping::Standard));
        chart.series[0].color = Some(0);
        chart.series[1].color = Some(4);
        let normal = chart.normal();
        assert_eq!(normal.series[0].color, None);
        assert_eq!(normal.series[1].color, Some(4));
        assert_eq!(normal.normal(), normal, "a second run changes nothing");
    }

    #[test]
    fn a_charts_cost_counts_its_cells_and_its_text() {
        assert_eq!(Chart::default().cost(), 1);
        let small = Chart {
            categories: texts(&["Jan", "Feb", "Mar", "Apr"]),
            series: vec![
                series("Desktop", &[Some(1.0); 4], None),
                series("Mobile", &[Some(1.0); 4], None),
            ],
            ..Chart::default()
        };
        assert_eq!(small.cost(), 9, "8 cells and 25 bytes");
        let full = Chart {
            categories: vec![String::new(); MAX_POINTS],
            series: vec![series("", &[Some(1.0); MAX_POINTS], None); 25],
            ..Chart::default()
        };
        assert_eq!(full.cost(), 100_000);
        let long = Chart {
            categories: vec!["a".repeat(MAX_TEXT); MAX_POINTS],
            series: vec![series("", &[None; MAX_POINTS], None)],
            ..Chart::default()
        };
        assert_eq!(long.cost(), 67_750, "4,000 cells and 1,020,000 bytes");
    }

    #[test]
    fn switching_rows_and_columns_transposes_the_table() {
        let chart = Chart {
            categories: texts(&["Q1", "Q2", "Q3"]),
            series: vec![
                Series {
                    color: Some(3),
                    ..series("North", &[Some(1.0), Some(2.0), Some(3.0)], None)
                },
                series("South", &[Some(4.0), None, Some(6.0)], None),
            ],
            ..Chart::default()
        };
        let switched = chart.switched().expect("a column chart switches");
        assert_eq!(switched.categories, texts(&["North", "South"]));
        let rows: Vec<(&str, &[Option<f64>])> = switched
            .series
            .iter()
            .map(|s| (s.name.as_str(), s.values.as_slice()))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("Q1", &[Some(1.0), Some(4.0)][..]),
                ("Q2", &[Some(2.0), None][..]),
                ("Q3", &[Some(3.0), Some(6.0)][..]),
            ]
        );
        assert!(
            switched
                .series
                .iter()
                .all(|s| s.color.is_none() && s.x_values.is_none()),
            "coloured by place"
        );
        assert_eq!(Chart::sample(Kind::Scatter).switched(), None);
    }
}
