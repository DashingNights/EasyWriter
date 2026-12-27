//! A Word chart part made a Super chart (docs/plans/charts/one-model.md, "Conversion"; docs/design/specs/dt-39-word-charts.md,
//! "What converts"). It reads the plot area itself, beside `Chart::parse`, which is built to draw: each plot by the workbook's kind
//! rule (`Kind::of_plot`), the caches and literals as the file has them, both states of each axis's number format, and what a
//! Super chart leaves out, each by the spec's name.

use std::collections::{BTreeSet, HashSet};

use ew_doc::chart::{
    Axes, Axis, Blanks, Chart, FileSpec, Grid, Gridlines, Kind, Labels, Legend, MAX_CELLS,
    MAX_POINTS, MAX_SERIES, MAX_TEXT, PlotWords, SUPER_EXT_URI, Series,
};
use ew_doc::graphic::Embedded;
use ew_doc::{Document, numfmt};

use super::model as word;
use super::parse::{
    axis, axis_elements, labels, legend_pos, level_labels, read_series, show_values, title_of,
    truthy,
};
use crate::package::{EMBEDDED_PARTS, EmbeddedManifest, Rel, rel_is, rt};
use crate::units::int;
use crate::xml::{self, El};

/// What a Word chart becomes.
#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "the design's shape (docs/plans/charts/one-model.md, Types): one answer a chart, made once and taken apart at once"
)]
pub enum WordChart {
    /// A Super chart, not yet sanitized, and what it leaves out, each by the spec's name ("3-D look", "trendline",
    /// "link to Budget.xlsx").
    Converts { chart: Chart, left_out: Vec<String> },
    /// It stays a Word chart: its kind in the file's words (`bubbleChart`, `barChart+lineChart`, a `cx:` layout such as
    /// `waterfall`), which `ew_doc::chart::kept_kind_name` names, and why.
    Stays { kind: String, why: Stays },
}

/// Why a Word chart stays one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stays {
    /// A kind Super has no boilerplate for: a bubble, a stacked line, a scatter with lines, a `cx:` chart.
    Kind,
    /// Plots of two kinds.
    Combo,
    /// Its series are drawn against two value axes, and a Super chart has one.
    SecondAxis,
    /// No number in any series, and no extension of Super's that says there never was one.
    NoNumbers,
    /// Its chart part is missing or cannot be read.
    NoPart,
    /// Its table would not fit a Super chart's (255 series, 4,000 rows, 100,000 values), which would lose points.
    TooBig,
}

/// 1 January 1904, the 1904 date system's serial 0, in the 1900 system: a Super chart has no date system of its own.
const DAYS_1904: f64 = 1462.0;
/// Longest text of Super's extension that is parsed, bytes. A chart's own texts and colours stay far under it.
const MAX_SPEC: usize = 65_536;
/// What a Super chart leaves out of a Word chart's series, by element.
const SERIES_LEFT_OUT: [(&str, &str); 2] =
    [("c:trendline", "trendline"), ("c:errBars", "error bars")];
/// What a Super chart leaves out of a Word chart's plots, by element.
const PLOT_LEFT_OUT: [(&str, &str); 3] = [
    ("c:upDownBars", "up/down bars"),
    ("c:hiLowLines", "high-low lines"),
    ("c:dropLines", "drop lines"),
];

/// The Word chart `source` (a chart graphic's `source`) as a Super chart, or why it stays one. Its chart part, and the part's own
/// relationships, are read from `doc`'s passthrough; nothing is changed.
pub fn word_chart(doc: &Document, source: &Embedded) -> WordChart {
    let part = |kind: &str| {
        source
            .refs
            .iter()
            .find(|r| !r.external && rel_is(&r.kind, kind))
    };
    let parsed = |name: &str| {
        doc.passthrough
            .get(name)
            .and_then(|bytes| xml::parse(bytes).ok())
    };
    if let Some(chart) = part(rt::CHART) {
        return match parsed(&chart.target) {
            Some(space) => chart_of_part(&space, part_rels(doc, &chart.target).as_deref()),
            None => stays("", Stays::NoPart),
        };
    }
    let space = part(rt::CHART_EX).and_then(|r| parsed(&r.target));
    chart_ex_stays(space.as_ref())
}

/// Why an Office 2016 chart (`cx:chartSpace`) stays as the file had it: its kind is its layout's name, or the part is missing.
pub fn chart_ex_stays(space: Option<&El>) -> WordChart {
    match space {
        Some(space) => {
            let layout = space
                .find("cx:series")
                .and_then(|s| s.attr("layoutId"))
                .unwrap_or("");
            stays(layout, Stays::Kind)
        }
        None => stays("", Stays::NoPart),
    }
}

fn stays(kind: &str, why: Stays) -> WordChart {
    WordChart::Stays {
        kind: kind.to_string(),
        why,
    }
}

/// The relationships of `part` as the reader kept them (`EMBEDDED_PARTS`); None when the document does not hold them.
fn part_rels(doc: &Document, part: &str) -> Option<Vec<Rel>> {
    let mut manifest = EmbeddedManifest::parse(doc.passthrough.get(EMBEDDED_PARTS)?);
    manifest.parts.remove(part).map(|p| p.rels)
}

/// One plot of the plot area (`c:barChart`, `c:line3DChart`, ...).
struct Plot<'a> {
    el: &'a El,
    /// Its name in the file's words, with no prefix (`bar3DChart`).
    name: &'a str,
    /// The flat element a 3-D one is read as (`barChart`).
    flat: &'a str,
    kind: Option<Kind>,
}

impl<'a> Plot<'a> {
    fn of(el: &'a El) -> Plot<'a> {
        let name = el.name.split_once(':').map_or(el.name.as_str(), |(_, n)| n);
        let flat = match name {
            "bar3DChart" => "barChart",
            "line3DChart" => "lineChart",
            "area3DChart" => "areaChart",
            "pie3DChart" => "pieChart",
            other => other,
        };
        let val = |n: &str| el.child(n).and_then(|c| c.attr("val"));
        let sers: Vec<&El> = el.children("c:ser").collect();
        let kind = Kind::of_plot(&PlotWords {
            element: flat,
            bar_dir: val("c:barDir"),
            grouping: val("c:grouping"),
            style: val("c:scatterStyle").or_else(|| val("c:radarStyle")),
            markers_hidden: if sers.is_empty() {
                !el.child("c:marker")
                    .is_some_and(|m| m.attr("val").is_none_or(truthy))
            } else {
                sers.iter().all(|s| {
                    s.child("c:marker")
                        .and_then(|m| m.child("c:symbol"))
                        .and_then(|y| y.attr("val"))
                        == Some("none")
                })
            },
            lines: sers.iter().any(|s| draws_line(s)),
        });
        Plot {
            el,
            name,
            flat,
            kind,
        }
    }

    fn three_d(&self) -> bool {
        self.name != self.flat
    }
}

/// Whether a series draws a line between its points, by the workbook's rule (the vendored reader's import/charts.rs, `line`): an
/// `a:ln` that is not `a:noFill`, or `c:smooth` on.
fn draws_line(ser: &El) -> bool {
    ser.child("c:spPr")
        .and_then(|p| p.child("a:ln"))
        .is_some_and(|ln| ln.child("a:noFill").is_none())
        || ser
            .child("c:smooth")
            .and_then(|s| s.attr("val"))
            .is_some_and(|v| v == "1" || v == "true")
}

/// The chart a parsed `c:chartSpace` holds, or why it stays a chart kept as the file wrote it, in any Office file. `rels` are
/// the part's own relationships, when the holder keeps them.
pub fn chart_of_part(space: &El, rels: Option<&[Rel]>) -> WordChart {
    let Some((chart_el, area)) = space
        .child("c:chart")
        .and_then(|c| Some((c, c.child("c:plotArea")?)))
    else {
        return stays("", Stays::NoPart);
    };
    let plots: Vec<Plot<'_>> = area
        .els()
        .filter(|e| e.name.ends_with("Chart"))
        .map(Plot::of)
        .collect();
    let (kind, name) = match kind_of(&plots) {
        Ok(found) => found,
        Err((kind, why)) => return WordChart::Stays { kind, why },
    };
    if on_two_value_axes(area, &plots, kind) {
        return stays(name, Stays::SecondAxis);
    }
    if too_big(&plots) {
        return stays(name, Stays::TooBig);
    }
    let scatter = kind == Kind::Scatter;
    let date1904 = space
        .child("c:date1904")
        .is_some_and(|d| d.attr("val").is_none_or(truthy));
    let (sers, words, shown) = ordered_series(&plots, scatter);
    let spec = super_spec(space, kind, sers.len());
    if spec.is_none() && words.iter().all(|s| s.values.iter().all(Option::is_none)) {
        return stays(name, Stays::NoNumbers);
    }
    let (categories, groups) = if scatter {
        (Vec::new(), Vec::new())
    } else {
        sers.iter()
            .find_map(|s| s.child("c:cat"))
            .map(|c| {
                level_labels(c, MAX_POINTS, MAX_TEXT).unwrap_or_else(|| {
                    (labels(Some(c), MAX_POINTS, date1904, MAX_TEXT), Vec::new())
                })
            })
            .unwrap_or_default()
    };
    let first = words.first();
    let (cat_el, val_el) = axis_elements(area, scatter);
    let x_code = first.and_then(|s| s.x_fmt.as_deref()).filter(|_| scatter);
    let (category, category_grid) = axis_of(cat_el, x_code);
    let (value, value_grid) = axis_of(val_el, first.and_then(|s| s.fmt.as_deref()));
    // The horizontal axis writes a scatter's x values in its own code, else the cache's, as the Word reader does (plot.rs's
    // `Axes::of`): when that is a date code, a 1904 part's serials move into the 1900 system.
    let x_dates = date1904
        && scatter
        && category
            .format
            .as_deref()
            .or(category.source_format.as_deref())
            .is_some_and(numfmt::is_date_code);
    let title = title_of(chart_el, &words, MAX_TEXT);
    let mut chart = Chart {
        kind,
        series: words
            .into_iter()
            .map(|s| series_of(s, scatter, x_dates))
            .collect(),
        categories,
        title,
        legend: legend_of(legend_pos(chart_el)),
        axes: Axes { category, value },
        gridlines: Gridlines {
            category: category_grid,
            value: value_grid,
        },
        labels: if shown {
            Labels::Values
        } else {
            Labels::Hidden
        },
        blanks: Blanks::of_xml(chart_el.child("c:dispBlanksAs").and_then(|d| d.attr("val"))),
        ..Chart::default()
    };
    let mut x_text_left_out = false;
    if scatter {
        match with_x_labels(&chart, &sers) {
            Some(labelled) => chart = labelled,
            None => x_text_left_out = sers.iter().any(|s| holds_x_text(s)),
        }
    }
    match spec {
        Some(spec) => take_spec(&mut chart, spec),
        None => {
            if !kind.has_axes() {
                chart.gridlines = Gridlines::default();
            }
            colour_by_index(&mut chart.series, &sers);
        }
    }
    if !chart.fits_table() {
        return stays(name, Stays::TooBig);
    }
    let left_out = left_out(space, area, &plots, &sers, x_text_left_out, rels, &groups);
    WordChart::Converts { chart, left_out }
}

/// The one kind of the plots, with their name in the file's words, or why they stay: plots whose flat elements or kinds differ
/// are a combo, and a plot `Kind::of_plot` has no kind for stays. A plot area with no plot holds no numbers.
fn kind_of<'a>(plots: &[Plot<'a>]) -> Result<(Kind, &'a str), (String, Stays)> {
    let Some(first) = plots.first() else {
        return Err((String::new(), Stays::NoNumbers));
    };
    if plots
        .iter()
        .any(|p| p.flat != first.flat || p.kind != first.kind)
    {
        let names: Vec<&str> = plots.iter().map(|p| p.name).collect();
        return Err((names.join("+"), Stays::Combo));
    }
    match first.kind {
        Some(kind) => Ok((kind, first.name)),
        None => Err((first.name.to_string(), Stays::Kind)),
    }
}

/// Whether the series are drawn against two value axes: plots that name different axes, or a second value axis beside the
/// category axis of a chart that is not a scatter.
fn on_two_value_axes(area: &El, plots: &[Plot<'_>], kind: Kind) -> bool {
    let axes = |p: &Plot<'_>| -> BTreeSet<String> {
        p.el.children("c:axId")
            .filter_map(|id| id.attr("val"))
            .map(str::to_string)
            .collect()
    };
    let mut named = plots.iter().map(axes);
    let first = named.next();
    named.any(|ids| Some(ids) != first)
        || (kind != Kind::Scatter && area.children("c:valAx").count() > 1)
}

/// What Super's extension in the part says, when it fits: it is of the chart's kind and has a colour for each of its `series`
/// series. Office keeps the extension while it changes the chart, so one that no longer fits says nothing.
fn super_spec(space: &El, kind: Kind, series: usize) -> Option<FileSpec> {
    let text = space
        .child("c:extLst")?
        .children("c:ext")
        .find(|e| e.attr("uri") == Some(SUPER_EXT_URI))?
        .els()
        .find(|e| e.local() == "spec")?
        .text();
    if text.len() > MAX_SPEC {
        return None;
    }
    let spec: FileSpec = serde_json::from_str(&text).ok()?;
    (spec.chart.kind == kind && spec.colors.len() == series).then_some(spec)
}

/// Gives `chart` what its part cannot hold from Super's extension: the palette, the extras, the description, the series'
/// colours by place, and for a kind without axes the axes' settings and the gridlines. The rest is the part's, which Office may
/// have changed.
fn take_spec(chart: &mut Chart, spec: FileSpec) {
    let FileSpec {
        chart: said,
        colors,
    } = spec;
    chart.palette = said.palette;
    chart.extras = said.extras;
    chart.description = said.description;
    for (s, color) in chart.series.iter_mut().zip(colors) {
        s.color = color;
    }
    if !chart.kind.has_axes() {
        chart.gridlines = said.gridlines;
        let Axes { category, value } = said.axes;
        for (axis, said) in [
            (&mut chart.axes.category, category),
            (&mut chart.axes.value, value),
        ] {
            let source_format = axis.source_format.take();
            *axis = Axis {
                source_format,
                ..said
            };
        }
    }
}

/// Gives each series the colour of its `c:idx`, which Office keeps when it moves one, when every series has its own and one is
/// not its place.
fn colour_by_index(series: &mut [Series], sers: &[&El]) {
    let index = |s: &&El| {
        let val = s.child("c:idx")?.attr("val").and_then(int)?;
        usize::try_from(val).ok()
    };
    let Some(indices) = sers.iter().map(index).collect::<Option<Vec<usize>>>() else {
        return;
    };
    let distinct: HashSet<usize> = indices.iter().copied().collect();
    if distinct.len() == indices.len() && indices.iter().enumerate().any(|(i, n)| i != *n) {
        for (s, n) in series.iter_mut().zip(indices) {
            s.color = Some(n);
        }
    }
}

/// `chart`, a scatter, with its series' X labels as the categories and its points at 1, 2, 3, when every series has the same
/// labels. None when they differ, or when the model reads the labels as numbers, which would move the points.
fn with_x_labels(chart: &Chart, sers: &[&El]) -> Option<Chart> {
    let (first, rest) = sers.split_first()?;
    let categories = x_labels(first)?;
    if rest
        .iter()
        .any(|s| x_labels(s).as_ref() != Some(&categories))
    {
        return None;
    }
    let mut labelled = Chart {
        categories,
        ..chart.clone()
    };
    for s in &mut labelled.series {
        s.x_values = None;
    }
    let mut table = labelled.clone();
    table.sanitize();
    table
        .series
        .first()
        .is_some_and(|s| s.x_values.is_none())
        .then_some(labelled)
}

/// The labels of a scatter series' `c:xVal` when it holds text (a string cache or literal). None for numbers, for a reference
/// with no cache and for levels.
fn x_labels(ser: &El) -> Option<Vec<String>> {
    let x = ser.child("c:xVal")?;
    x.find("c:strCache").or_else(|| x.find("c:strLit"))?;
    // The date system matters to a number with a date code alone.
    Some(labels(Some(x), MAX_POINTS, false, MAX_TEXT))
}

/// Whether a scatter series' `c:xVal` holds text of any form, levels too.
fn holds_x_text(ser: &El) -> bool {
    ser.child("c:xVal").is_some_and(|x| {
        ["c:strCache", "c:strLit", "c:multiLvlStrCache"]
            .into_iter()
            .any(|n| x.find(n).is_some())
    })
}

/// Whether the part holds more than a Super chart's table can (255 series, 4,000 points a series, 100,000 values), counted from
/// the file's own counts before `read_series` cuts at the reader's wider caps (256 series, 10,000 points).
fn too_big(plots: &[Plot<'_>]) -> bool {
    let sers: Vec<&El> = plots.iter().flat_map(|p| p.el.children("c:ser")).collect();
    if sers.len() > MAX_SERIES {
        return true;
    }
    let mut values = 0_usize;
    for ser in sers {
        let points = ["c:cat", "c:val", "c:xVal", "c:yVal"]
            .into_iter()
            .filter_map(|n| ser.child(n))
            .map(points_of)
            .max()
            .unwrap_or(0);
        if points > MAX_POINTS {
            return true;
        }
        values += points;
    }
    values > MAX_CELLS
}

/// The points a `c:cat`, `c:val`, `c:xVal` or `c:yVal` holds: its cache's or literal's `c:ptCount`, or more when a point's index is
/// past it.
fn points_of(el: &El) -> usize {
    let Some(cache) = ["c:strCache", "c:numCache", "c:strLit", "c:numLit"]
        .into_iter()
        .find_map(|n| el.find(n))
    else {
        return 0;
    };
    let index = |v: Option<&str>| {
        v.and_then(int)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0)
    };
    let declared = index(cache.child("c:ptCount").and_then(|c| c.attr("val")));
    cache
        .children("c:pt")
        .map(|p| index(p.attr("idx")).saturating_add(1))
        .fold(declared, usize::max)
}

/// Every plot's series joined in `c:order` (one with none after the rest, in file order): their elements, the series as the
/// reader reads them (the caches and literals as the file has them, before its percent step), and whether any shows its values
/// as labels (its own `c:dLbls`, else its plot's, which also speaks for a plot with no series).
fn ordered_series<'a>(plots: &[Plot<'a>], scatter: bool) -> (Vec<&'a El>, Vec<word::Series>, bool) {
    let mut read: Vec<(i64, &El, word::Series, bool)> = Vec::new();
    let mut empty_shown = false;
    for p in plots {
        let shown = show_values(p.el.child("c:dLbls"));
        empty_shown |= shown == Some(true) && p.el.child("c:ser").is_none();
        for (el, s) in
            p.el.children("c:ser")
                .zip(read_series(p.el, scatter, &[], MAX_TEXT))
        {
            let order = el
                .child("c:order")
                .and_then(|o| o.attr("val"))
                .and_then(int)
                .unwrap_or(i64::MAX);
            let on = s.labels.or(shown).unwrap_or(false);
            read.push((order, el, s, on));
        }
    }
    read.sort_by_key(|r| r.0);
    let shown = empty_shown || read.iter().any(|r| r.3);
    let (sers, words): (Vec<&El>, Vec<word::Series>) =
        read.into_iter().map(|(_, el, s, _)| (el, s)).unzip();
    (sers, words, shown)
}

/// A Super chart's series from the reader's: a scatter's with its x values (1, 2, 3 for a series with none in the file), as
/// long as its values, each moved by [`DAYS_1904`] when `to_1900`.
fn series_of(s: word::Series, scatter: bool, to_1900: bool) -> Series {
    let word::Series {
        name,
        mut values,
        mut xs,
        ..
    } = s;
    let x_values = if scatter {
        let n = values.len().max(xs.len());
        values.resize(n, None);
        xs.resize(n, None);
        if to_1900 {
            for x in xs.iter_mut().flatten() {
                *x += DAYS_1904;
            }
        }
        Some(xs)
    } else {
        None
    };
    Series {
        name,
        values,
        x_values,
        color: None,
    }
}

/// An axis and its gridlines from a Word axis element: shown unless `c:delete`, its title, its own code only when it is not
/// linked to the source (the reader's `Axis::fmt`), and `source`, the cache's code. "General" is none in both. An axis the part
/// does not have shows, as a workbook reads one.
fn axis_of(el: Option<&El>, source: Option<&str>) -> (Axis, Grid) {
    let source_format = code(source);
    let Some(el) = el else {
        return (
            Axis {
                source_format,
                ..Axis::default()
            },
            Grid::default(),
        );
    };
    let read = axis(Some(el));
    let grid = Grid {
        major: el.child("c:majorGridlines").is_some(),
        minor: el.child("c:minorGridlines").is_some(),
    };
    let axis = Axis {
        title: read.title,
        shown: !read.deleted,
        format: code(read.fmt.as_deref()),
        source_format,
    };
    (axis, grid)
}

/// A number format code, none when it is empty or "General".
fn code(code: Option<&str>) -> Option<String> {
    code.filter(|c| !c.trim().is_empty() && !c.eq_ignore_ascii_case("general"))
        .map(str::to_string)
}

fn legend_of(pos: Option<word::Pos>) -> Legend {
    match pos {
        None => Legend::Hidden,
        Some(word::Pos::Top) => Legend::Top,
        Some(word::Pos::Bottom) => Legend::Bottom,
        Some(word::Pos::Left) => Legend::Left,
        Some(word::Pos::Right) => Legend::Right,
    }
}

/// What the Super chart leaves out, each once, in the spec's words (dt-39-word-charts.md, "What converts").
fn left_out(
    space: &El,
    area: &El,
    plots: &[Plot<'_>],
    sers: &[&El],
    x_text: bool,
    rels: Option<&[Rel]>,
    groups: &[String],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if plots.iter().any(Plot::three_d) {
        push_once(&mut out, "3-D look");
    }
    if x_text {
        push_once(&mut out, "text in the X column");
    }
    for (element, what) in SERIES_LEFT_OUT {
        if sers.iter().any(|s| s.child(element).is_some()) {
            push_once(&mut out, what);
        }
    }
    for (element, what) in PLOT_LEFT_OUT {
        if plots.iter().any(|p| p.el.child(element).is_some()) {
            push_once(&mut out, what);
        }
    }
    if area.child("c:dTable").is_some() {
        push_once(&mut out, "data table");
    }
    if let Some(link) = link(space, rels) {
        push_once(&mut out, &link);
    }
    if !groups.is_empty() {
        push_once(&mut out, &category_groups(groups));
    }
    out
}

/// Most outer category labels named in the "category groups" entry; the rest are counted.
const GROUPS_NAMED: usize = 5;

/// The left-out entry for a two-level category's outer level: "category groups (2025, 2026)", the first five named and the
/// rest counted ("... 2024 and 3 more").
fn category_groups(groups: &[String]) -> String {
    let named = groups[..groups.len().min(GROUPS_NAMED)].join(", ");
    match groups.len().saturating_sub(GROUPS_NAMED) {
        0 => format!("category groups ({named})"),
        more => format!("category groups ({named} and {more} more)"),
    }
}

fn push_once(out: &mut Vec<String>, what: &str) {
    if !out.iter().any(|w| w == what) {
        out.push(what.to_string());
    }
}

/// The entry for a chart that reads another file (`c:externalData` whose relationship is external): "link to" and the file's
/// name, or "link to another file" when the document does not hold the part's relationships. None for the workbook Word embeds.
fn link(space: &El, rels: Option<&[Rel]>) -> Option<String> {
    let id = space.child("c:externalData")?.attr("r:id")?;
    match rels.map(|rels| rels.iter().find(|r| r.id == id)) {
        Some(Some(rel)) if !rel.external => None,
        Some(Some(rel)) => Some(format!("link to {}", file_name(&rel.target))),
        _ => Some("link to another file".to_string()),
    }
}

/// The file a link's target names (`file:///C:\Data\My%20Budget.xlsx`): its last path segment, its `%` escapes decoded.
fn file_name(target: &str) -> String {
    let last = target.rsplit(['/', '\\']).next().unwrap_or(target);
    let bytes = last.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let escaped = last
            .get(i + 1..i + 3)
            .filter(|h| b == b'%' && h.bytes().all(|c| c.is_ascii_hexdigit()))
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match escaped {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b);
                i += 1;
            }
        }
    }
    let name = String::from_utf8_lossy(&out).into_owned();
    if name.is_empty() {
        target.to_string()
    } else {
        name
    }
}

#[cfg(test)]
mod tests;
