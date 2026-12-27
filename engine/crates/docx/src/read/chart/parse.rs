use std::collections::{HashMap, HashSet};

use ew_doc::numfmt::category_text;

use super::model::{Axis, Grouping, Kind, Layout, Plot, Pos, Series, ValueAxis};
use super::plot::label;
use super::{
    Chart, El, FONT, LINE_W, MAX_CELLS, MAX_LABEL, MAX_POINTS, MAX_RADAR_SERIES, MAX_SERIES,
    MAX_SPOKES, Rgb, Undrawn, fill_colour, int, measure, slot, unsupported_name,
};

const COMBO: Undrawn = Undrawn::Unsupported("Combo chart");

pub(super) fn types(area: &El) -> impl Iterator<Item = &El> {
    area.els().filter(|e| e.name.ends_with("Chart"))
}

/// The types that hold a series and how they all lay out; the others draw nothing. An error when one is not drawn here or when
/// they can't share a plot.
fn drawn_types(area: &El) -> Result<(Vec<(&El, Kind)>, Layout), Undrawn> {
    let unsupported = |ty: &El| Undrawn::Unsupported(unsupported_name(&ty.name));
    let mut drawn = Vec::new();
    for ty in types(area).filter(|ty| ty.child("c:ser").is_some()) {
        drawn.push((ty, Kind::of(&ty.name).ok_or_else(|| unsupported(ty))?));
    }
    let Some((first, kind)) = drawn.first() else {
        let known = types(area).any(|ty| Kind::of(&ty.name).is_some());
        return Err(match types(area).next() {
            Some(ty) if !known => unsupported(ty),
            _ => Undrawn::Empty,
        });
    };
    let layout = layout_of(first, *kind);
    let alike = drawn
        .iter()
        .all(|(ty, kind)| layout_of(ty, *kind) == layout);
    if drawn.len() > 1 && (layout == Layout::Round || !alike) {
        return Err(COMBO);
    }
    // Each holds a series, so no more than these fit.
    drawn.truncate(MAX_SERIES);
    Ok((drawn, layout))
}

fn layout_of(ty: &El, kind: Kind) -> Layout {
    match kind {
        Kind::Bar if ty.child("c:barDir").and_then(|d| d.attr("val")) == Some("bar") => {
            Layout::Sideways
        }
        Kind::Bar | Kind::Line | Kind::Area => Layout::Upright,
        Kind::Scatter => Layout::Points,
        Kind::Pie | Kind::Doughnut | Kind::Radar => Layout::Round,
    }
}

impl Chart {
    pub(super) fn parse(space: &El, theme: &[Rgb]) -> Result<Chart, Undrawn> {
        let chart = space.child("c:chart").ok_or(Undrawn::Empty)?;
        let area = chart.child("c:plotArea").ok_or(Undrawn::Empty)?;
        let (types, layout) = drawn_types(area)?;
        let scatter = layout == Layout::Points;
        let axes = ChartAxes::of(area, &types, scatter)?;
        let date1904 = space
            .child("c:date1904")
            .is_some_and(|d| d.attr("val").is_none_or(truthy));
        let mut room = Room::default();
        let mut plots: Vec<Plot> = types
            .iter()
            .zip(&axes.on)
            .map(|((ty, kind), axis)| {
                let series = room.read(ty, scatter, theme, MAX_LABEL);
                Plot::parse(ty, *kind, *axis, series)
            })
            .collect();
        let mut cats = types
            .iter()
            .filter_map(|(ty, _)| ty.children("c:ser").find_map(|s| s.child("c:cat")))
            .map(|c| labels(Some(c), MAX_POINTS, date1904, MAX_LABEL))
            .find(|cats| !cats.is_empty())
            .unwrap_or_default();
        let kind = plots.first().map(|p| p.kind);
        let mut lens = plots.iter().flat_map(|p| &p.series).map(|s| s.values.len());
        let n = if matches!(kind, Some(Kind::Pie | Kind::Doughnut)) {
            lens.next()
        } else {
            lens.max()
        };
        let (most_points, most_series) = if kind == Some(Kind::Radar) {
            (MAX_SPOKES, MAX_RADAR_SERIES)
        } else {
            (MAX_POINTS, MAX_SERIES)
        };
        let n = n.unwrap_or(0).max(cats.len()).min(most_points);
        // Every series is padded to `n` points, so keep only as many as the cell budget holds.
        let keep = MAX_CELLS
            .checked_div(n)
            .map_or(most_series, |k| k.clamp(1, most_series));
        let mut first = 0;
        for p in &mut plots {
            p.first = first;
            p.series.truncate(keep.saturating_sub(first));
            first += p.series.len();
        }
        plots.retain(|p| !p.series.is_empty());
        cats.resize(n, String::new());
        for p in &mut plots {
            for s in &mut p.series {
                s.values.resize(n, None);
                s.xs.resize(n, None);
                if s.labels == Some(true) {
                    s.raw = s.values.clone();
                }
            }
            if p.grouping == Grouping::Percent {
                to_percent(&mut p.series, n);
            }
        }
        let value_axis = |el: Option<&El>, which: ValueAxis| {
            let mut axis = axis(el);
            let mut on = plots.iter().filter(|p| p.axis == which);
            axis.fmt = if on.clone().any(|p| p.grouping == Grouping::Percent) {
                Some("0%".to_string())
            } else {
                axis.fmt
                    .or_else(|| on.find_map(|p| p.series.iter().find_map(|s| s.fmt.clone())))
            };
            axis
        };
        let far = axes
            .far
            .map(|el| match value_axis(Some(el), ValueAxis::Second) {
                deleted if deleted.deleted => Axis {
                    min: deleted.min,
                    max: deleted.max,
                    ..Axis::default()
                },
                shown => shown,
            });
        Ok(Chart {
            layout,
            n,
            cats,
            title: title_of(
                chart,
                match plots.as_slice() {
                    [lone] => &lone.series,
                    _ => &[],
                },
                MAX_LABEL,
            ),
            title_overlay: overlay(chart.child("c:title")),
            legend: legend_pos(chart),
            legend_overlay: overlay(chart.child("c:legend")),
            plot_fill: area.child("c:spPr").and_then(|p| fill_colour(p, theme)),
            text_color: space
                .child("c:txPr")
                .and_then(|t| t.find("a:defRPr"))
                .and_then(|d| fill_colour(d, theme)),
            accents: (4..10).map(|i| slot(theme, i)).collect(),
            cat: axis(axes.cat),
            val: value_axis(axes.val, ValueAxis::First),
            far,
            text_size: text_size(space),
            date1904,
            plot_border: area
                .child("c:spPr")
                .and_then(|p| p.child("a:ln"))
                .and_then(|l| fill_colour(l, theme)),
            plots,
        })
    }

    /// The value axis `which`; the first one for a second the chart lacks, on which no plot stands.
    pub(super) fn value_axis(&self, which: ValueAxis) -> &Axis {
        match which {
            ValueAxis::First => &self.val,
            ValueAxis::Second => self.far.as_ref().unwrap_or(&self.val),
        }
    }

    fn accent(&self, i: usize) -> Rgb {
        self.accents.get(i % 6).copied().unwrap_or(Rgb::BLACK)
    }

    /// Colour of series `j` of plot `p`: its own, else the accent of its place in the chart.
    pub(super) fn series_colour(&self, p: &Plot, j: usize) -> Rgb {
        p.series
            .get(j)
            .and_then(|s| s.color)
            .unwrap_or_else(|| self.accent(p.first + j))
    }

    /// Colour of point `i` of series `j` of plot `p`: its `c:dPt` override, else the varied accent (pie) or
    /// the series colour.
    pub(super) fn point_colour(&self, p: &Plot, j: usize, i: usize) -> Rgb {
        if let Some(Some(c)) = p.series.get(j).and_then(|s| s.points.get(i)) {
            return *c;
        }
        if p.vary {
            self.accent(i)
        } else {
            self.series_colour(p, j)
        }
    }

    pub(super) fn legend_entries(&self, p: &Plot) -> Vec<(String, Rgb)> {
        if matches!(p.kind, Kind::Pie | Kind::Doughnut) {
            return self
                .cats
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    (
                        if c.is_empty() {
                            (i + 1).to_string()
                        } else {
                            c.clone()
                        },
                        self.point_colour(p, 0, i),
                    )
                })
                .collect();
        }
        p.series
            .iter()
            .enumerate()
            .map(|(j, s)| {
                (
                    if s.name.is_empty() {
                        format!("Series {}", p.first + j + 1)
                    } else {
                        s.name.clone()
                    },
                    self.series_colour(p, j),
                )
            })
            .collect()
    }
}

impl Plot {
    fn parse(ty: &El, kind: Kind, axis: ValueAxis, mut series: Vec<Series>) -> Plot {
        let val = |name: &str| ty.child(name).and_then(|e| e.attr("val"));
        // The strict form writes these as percentages ("150%").
        let num = |name: &str| val(name).and_then(|v| int(v.trim_end_matches('%')));
        let type_labels = show_values(ty.child("c:dLbls"));
        for s in &mut series {
            s.labels = Some(s.labels.or(type_labels).unwrap_or(false));
        }
        Plot {
            kind,
            grouping: grouping_of(ty, kind),
            gap: num("c:gapWidth").unwrap_or(150).clamp(0, 500) as f32 / 100.0,
            overlap: num("c:overlap").unwrap_or(0).clamp(-100, 100) as f32 / 100.0,
            hole: num("c:holeSize").unwrap_or(50).clamp(10, 90) as f32 / 100.0,
            first_angle: num("c:firstSliceAng").unwrap_or(0).clamp(0, 360) as f64,
            radar_fill: val("c:radarStyle") == Some("filled"),
            radar_marks: val("c:radarStyle") == Some("marker"),
            vary: matches!(kind, Kind::Pie | Kind::Doughnut)
                && val("c:varyColors").is_none_or(truthy),
            label_pos: ty
                .child("c:dLbls")
                .and_then(|d| d.child("c:dLblPos"))
                .and_then(|p| p.attr("val"))
                .map(str::to_string),
            series,
            first: 0,
            axis,
        }
    }
}

fn grouping_of(ty: &El, kind: Kind) -> Grouping {
    match ty.child("c:grouping").and_then(|g| g.attr("val")) {
        Some("stacked") if matches!(kind, Kind::Bar | Kind::Area | Kind::Line) => Grouping::Stacked,
        Some("percentStacked") if matches!(kind, Kind::Bar | Kind::Area | Kind::Line) => {
            Grouping::Percent
        }
        _ => Grouping::Clustered,
    }
}

/// The series of a plot, each name cut to `text_cap` characters.
pub(super) fn read_series(ty: &El, scatter: bool, theme: &[Rgb], text_cap: usize) -> Vec<Series> {
    Room::default().read(ty, scatter, theme, text_cap)
}

/// What the types read so far leave of the most series and cells one chart holds.
pub(super) struct Room {
    series: usize,
    cells: usize,
}

impl Default for Room {
    fn default() -> Room {
        Room {
            series: MAX_SERIES,
            cells: MAX_CELLS,
        }
    }
}

impl Room {
    /// The series of `ty` that still fit, each name cut to `text_cap` characters.
    pub(super) fn read(
        &mut self,
        ty: &El,
        scatter: bool,
        theme: &[Rgb],
        text_cap: usize,
    ) -> Vec<Series> {
        let mut series = Vec::new();
        for ser in ty.children("c:ser").take(self.series) {
            let s = Series::parse(ser, scatter, theme, self.cells.min(MAX_POINTS), text_cap);
            self.cells = self.cells.saturating_sub(s.values.len().max(s.xs.len()));
            series.push(s);
        }
        self.series = self.series.saturating_sub(series.len());
        series
    }
}

/// Values as their share of each category's total (100% stacked charts).
fn to_percent(series: &mut [Series], n: usize) {
    for i in 0..n {
        let total: f64 = series
            .iter()
            .map(|s| s.values.get(i).copied().flatten().map_or(0.0, f64::abs))
            .sum();
        for s in series.iter_mut() {
            if let Some(Some(v)) = s.values.get_mut(i) {
                *v = if total > 0.0 { *v / total } else { 0.0 };
            }
        }
    }
}

/// The axis elements a chart's types stand on.
struct ChartAxes<'a> {
    /// The category axis (scatter: the horizontal value axis) of the first type whose own the file shows, else of the first.
    cat: Option<&'a El>,
    /// The value axis of the first type.
    val: Option<&'a El>,
    /// The value axis of the types that name another one.
    far: Option<&'a El>,
    /// The value axis each type stands on: `val` is the first, `far` the second.
    on: Vec<ValueAxis>,
}

impl<'a> ChartAxes<'a> {
    /// The axes `types` name by `c:axId`, and the plot area's first ones for a type that names none. An error when they need a
    /// third value axis, or one that reads as shares for one type and as values for another.
    fn of(area: &'a El, types: &[(&El, Kind)], scatter: bool) -> Result<ChartAxes<'a>, Undrawn> {
        let (first_cat, first_val) = axis_elements(area, scatter);
        let id = |e: &'a El| e.child("c:axId").and_then(|i| i.attr("val"));
        let mut by_id: HashMap<&str, &El> = HashMap::new();
        // The one type of a plot area stands on its first axes, whatever it names.
        if self::types(area).nth(1).is_some() {
            for axis in area.els().filter(|e| !e.name.ends_with("Chart")) {
                if let Some(id) = id(axis) {
                    by_id.entry(id).or_insert(axis);
                }
            }
        }
        let mut cats = Vec::new();
        let mut vals: Vec<(Option<&El>, bool)> = Vec::new();
        let mut on = Vec::with_capacity(types.len());
        for (ty, kind) in types {
            // A type names two axes, one for each direction.
            let named = ty
                .children("c:axId")
                .take(2)
                .filter_map(|i| by_id.get(i.attr("val")?).copied());
            let (own_cat, own_val) = axes_among(named, scatter);
            cats.extend(own_cat);
            let val = own_val.or(first_val);
            let shares = grouping_of(ty, *kind) == Grouping::Percent;
            let same = |(v, _): &(Option<&El>, bool)| {
                v.map(std::ptr::from_ref) == val.map(std::ptr::from_ref)
            };
            let at = vals.iter().position(same).unwrap_or(vals.len());
            if at == vals.len() {
                vals.push((val, shares));
            }
            if at > 1 || vals.get(at).is_some_and(|(_, s)| *s != shares) {
                return Err(COMBO);
            }
            on.push(if at == 0 {
                ValueAxis::First
            } else {
                ValueAxis::Second
            });
        }
        let shown = cats.iter().find(|a| !axis_deleted(a));
        let mut vals = vals.into_iter().map(|(v, _)| v);
        Ok(ChartAxes {
            cat: shown.or(cats.first()).copied().or(first_cat),
            val: vals.next().flatten(),
            far: vals.next().flatten(),
            on,
        })
    }
}

/// The elements of the category axis (scatter: the horizontal value axis) and the value axis of a plot area.
pub(super) fn axis_elements(plot: &El, scatter: bool) -> (Option<&El>, Option<&El>) {
    axes_among(plot.els(), scatter)
}

/// The first category axis (scatter: the horizontal value axis) and the first value axis among `els`.
fn axes_among<'a>(
    els: impl Iterator<Item = &'a El>,
    scatter: bool,
) -> (Option<&'a El>, Option<&'a El>) {
    let els: Vec<&El> = els.collect();
    let vals_ax: Vec<&El> = els
        .iter()
        .copied()
        .filter(|e| e.name == "c:valAx")
        .collect();
    let horiz_pos = |a: &&El| {
        matches!(
            a.child("c:axPos").and_then(|p| p.attr("val")),
            Some("b" | "t")
        )
    };
    let (val_el, x_el) = if scatter {
        let x = vals_ax
            .iter()
            .copied()
            .find(horiz_pos)
            .or_else(|| vals_ax.first().copied());
        let y = vals_ax
            .iter()
            .copied()
            .find(|a| !horiz_pos(a))
            .or_else(|| vals_ax.iter().copied().find(|a| Some(*a) != x));
        (y, x)
    } else {
        (vals_ax.first().copied(), None)
    };
    let cat_el = els
        .into_iter()
        .find(|e| matches!(e.name.as_str(), "c:catAx" | "c:dateAx"));
    (if scatter { x_el } else { cat_el }, val_el)
}

/// The chart's title. An empty `c:title` shows the series name (Word's automatic title of a
/// one-series chart) unless the automatic title is deleted.
pub(super) fn title_of(chart: &El, series: &[Series], text_cap: usize) -> Option<String> {
    let auto_deleted = chart
        .child("c:autoTitleDeleted")
        .and_then(|a| a.attr("val"))
        .is_some_and(truthy);
    let auto = if !auto_deleted && series.len() == 1 {
        series
            .first()
            .map(|s| s.name.clone())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    chart
        .child("c:title")
        .and_then(|t| title_text(t, text_cap).or(auto))
}

/// Whether a `c:dLbls` shows the values (`None` when there's none, or it doesn't say).
pub(super) fn show_values(d: Option<&El>) -> Option<bool> {
    let d = d?;
    if d.child("c:delete")
        .and_then(|e| e.attr("val"))
        .is_some_and(truthy)
    {
        return Some(false);
    }
    d.child("c:showVal")
        .map(|v| v.attr("val").is_none_or(truthy))
}

/// Whether `e`'s `c:overlay` is on (the title or legend sits over the plot).
fn overlay(e: Option<&El>) -> bool {
    e.is_some_and(|e| {
        e.child("c:overlay")
            .and_then(|o| o.attr("val"))
            .is_some_and(truthy)
    })
}

pub(super) fn legend_pos(chart: &El) -> Option<Pos> {
    chart.child("c:legend").map(|l| {
        match l
            .child("c:legendPos")
            .and_then(|p| p.attr("val"))
            .unwrap_or("r")
        {
            "l" => Pos::Left,
            "t" | "tr" => Pos::Top,
            "b" => Pos::Bottom,
            _ => Pos::Right,
        }
    })
}

/// The chart's text size (its `c:txPr` default run size), points.
pub(super) fn text_size(space: &El) -> f32 {
    space
        .child("c:txPr")
        .and_then(|t| t.find("a:defRPr"))
        .and_then(|d| d.attr("sz"))
        .and_then(int)
        .map_or(FONT, |v| (v as f32 / 100.0).clamp(6.0, 24.0))
}

impl Series {
    fn parse(ser: &El, scatter: bool, theme: &[Rgb], cap: usize, text_cap: usize) -> Series {
        let name = ser
            .child("c:tx")
            .and_then(|t| t.find("c:v"))
            .map(|v| label(v.text().trim(), text_cap))
            .unwrap_or_default();
        let sp = ser.child("c:spPr");
        let ln = sp.and_then(|p| p.child("a:ln"));
        let marker = ser
            .child("c:marker")
            .and_then(|m| m.child("c:spPr"))
            .and_then(|p| fill_colour(p, theme));
        let color = sp
            .and_then(|p| fill_colour(p, theme))
            .or_else(|| ln.and_then(|l| fill_colour(l, theme)))
            .or(marker);
        let line_w = ln
            .and_then(|l| l.attr("w"))
            .and_then(|v| measure(v, 12_700.0))
            .map_or(LINE_W, |w| w.clamp(0.0, 20.0));
        let line = ln.is_none_or(|l| l.child("a:noFill").is_none());
        let (values, fmt) = numbers(ser.child(if scatter { "c:yVal" } else { "c:val" }), cap);
        let (mut xs, x_fmt) = if scatter {
            numbers(ser.child("c:xVal"), cap)
        } else {
            (Vec::new(), None)
        };
        if scatter && xs.is_empty() {
            xs = (1..=values.len()).map(|i| Some(i as f64)).collect();
        }
        let mut points = vec![None; values.len()];
        for dpt in ser.children("c:dPt") {
            let i = dpt
                .child("c:idx")
                .and_then(|e| e.attr("val"))
                .and_then(int)
                .and_then(|i| usize::try_from(i).ok());
            let c = dpt.child("c:spPr").and_then(|p| fill_colour(p, theme));
            if let Some(slot) = i.and_then(|i| points.get_mut(i)) {
                *slot = c;
            }
        }
        let labels = show_values(ser.child("c:dLbls"));
        Series {
            name,
            color,
            line_w,
            line,
            values,
            xs,
            points,
            fmt,
            x_fmt,
            labels,
            raw: Vec::new(),
        }
    }
}

/// Longest number-format code honoured (the limit spreadsheet apps use); longer ones are ignored.
const MAX_FORMAT_CODE: usize = 255;

/// Category labels of a `c:cat` (string or number cache), capped. Numbers show in the cache's
/// format code (dates included); text and `General` numbers as they are stored.
pub(super) fn labels(el: Option<&El>, cap: usize, date1904: bool, text_cap: usize) -> Vec<String> {
    let Some(el) = el else { return Vec::new() };
    let Some(cache) = el
        .find("c:strCache")
        .or_else(|| el.find("c:numCache"))
        .or_else(|| el.find("c:strLit"))
        .or_else(|| el.find("c:numLit"))
    else {
        return Vec::new();
    };
    let code = cache.child("c:formatCode").map(|f| f.text()).filter(|f| {
        !f.is_empty() && f.len() <= MAX_FORMAT_CODE && !f.eq_ignore_ascii_case("General")
    });
    pts(cache, cap)
        .into_iter()
        .map(|p| {
            let text = p.unwrap_or_default();
            match (code.as_deref(), text.trim().parse::<f64>()) {
                (Some(code), Ok(v)) if v.is_finite() => {
                    label(&category_text(v, code, 1.0, date1904), text_cap)
                }
                _ => label(&text, text_cap),
            }
        })
        .collect()
}

/// Most category levels read from one chart, the inner ones first. It bounds the work a hostile part can ask for.
const MAX_LEVELS: usize = 128;

/// A category's labels in levels (`c:multiLvlStrRef`): one label a row, its levels' labels joined by a space from the outermost
/// in and cut to `text_cap` characters, and the outer levels' own labels, each once, in file order. An outer label holds for its
/// row and the rows after it up to its level's next one. None when `cat` holds no level.
pub(super) fn level_labels(
    cat: &El,
    cap: usize,
    text_cap: usize,
) -> Option<(Vec<String>, Vec<String>)> {
    let cache = cat.child("c:multiLvlStrRef")?.child("c:multiLvlStrCache")?;
    let levels: Vec<Vec<Option<String>>> = cache
        .children("c:lvl")
        .take(MAX_LEVELS)
        .map(|level| pts(level, cap))
        .collect();
    let (_, outer) = levels.split_first()?;
    let mut groups: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for text in outer.iter().flatten().flatten() {
        let text = label(text, text_cap);
        if !text.is_empty() && seen.insert(text.clone()) {
            groups.push(text);
        }
    }
    // The declared count keeps the rows at the end that no level labels.
    let declared = pts(cache, cap).len();
    let count = levels.iter().map(Vec::len).fold(declared, usize::max);
    let mut rows = vec![String::new(); count];
    for (depth, level) in levels.iter().enumerate().rev() {
        let mut held = String::new();
        for (i, row) in rows.iter_mut().enumerate() {
            let own = level.get(i).and_then(Option::as_deref).unwrap_or_default();
            let own = own.trim();
            // The innermost level labels its own row alone.
            if depth == 0 || !own.is_empty() {
                held = label(own, text_cap);
            }
            if held.is_empty() {
                continue;
            }
            if !row.is_empty() {
                row.push(' ');
            }
            row.push_str(&held);
            *row = label(row, text_cap);
        }
    }
    Some((rows, groups))
}

/// Values of a `c:val`-style element (number cache or literal), capped; with its format code.
pub(super) fn numbers(el: Option<&El>, cap: usize) -> (Vec<Option<f64>>, Option<String>) {
    let Some(cache) = el.and_then(|e| e.find("c:numCache").or_else(|| e.find("c:numLit"))) else {
        return (Vec::new(), None);
    };
    let fmt = cache
        .child("c:formatCode")
        .map(|f| f.text())
        .filter(|f| !f.is_empty() && f.len() <= MAX_FORMAT_CODE);
    let vals = pts(cache, cap)
        .into_iter()
        .map(|p| {
            p.and_then(|t| t.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
        })
        .collect();
    (vals, fmt)
}

/// The `c:pt` texts of a cache by index. Indexes and counts from the file are capped.
fn pts(cache: &El, cap: usize) -> Vec<Option<String>> {
    let declared = cache
        .child("c:ptCount")
        .and_then(|c| c.attr("val"))
        .and_then(int)
        .unwrap_or(0)
        .clamp(0, cap as i64) as usize;
    let mut out: Vec<Option<String>> = vec![None; declared];
    for p in cache.children("c:pt") {
        let Some(i) = p
            .attr("idx")
            .and_then(int)
            .and_then(|i| usize::try_from(i).ok())
        else {
            continue;
        };
        if i >= cap {
            continue;
        }
        if out.len() <= i {
            out.resize(i + 1, None);
        }
        if let Some(slot) = out.get_mut(i) {
            *slot = p.child("c:v").map(|v| v.text());
        }
    }
    out
}

pub(super) fn axis(a: Option<&El>) -> Axis {
    let Some(a) = a else {
        return Axis {
            deleted: true,
            ..Default::default()
        };
    };
    let scaling = a.child("c:scaling");
    let num = |n: &str| {
        scaling
            .and_then(|s| s.child(n))
            .and_then(|e| e.attr("val"))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };
    Axis {
        deleted: axis_deleted(a),
        labels: a.child("c:tickLblPos").and_then(|p| p.attr("val")) != Some("none"),
        grid: a.child("c:majorGridlines").is_some(),
        title: a.child("c:title").and_then(|t| title_text(t, MAX_LABEL)),
        line: a
            .child("c:spPr")
            .and_then(|p| p.child("a:ln"))
            .and_then(|l| l.child("a:noFill"))
            .is_none(),
        mid: a.child("c:crossBetween").and_then(|c| c.attr("val")) == Some("midCat"),
        min: num("c:min"),
        max: num("c:max"),
        fmt: a
            .child("c:numFmt")
            .filter(|f| f.attr("sourceLinked") != Some("1"))
            .and_then(|f| f.attr("formatCode"))
            .filter(|f| f.len() <= MAX_FORMAT_CODE)
            .map(str::to_string),
    }
}

fn axis_deleted(a: &El) -> bool {
    a.child("c:delete")
        .and_then(|d| d.attr("val"))
        .is_some_and(truthy)
}

fn title_text(t: &El, text_cap: usize) -> Option<String> {
    let tx = t.child("c:tx")?;
    let s = match tx.child("c:rich") {
        Some(rich) => {
            let mut s = String::new();
            rich_into(rich, &mut s);
            s
        }
        None => tx.find("c:v").map(|v| v.text()).unwrap_or_default(),
    };
    let s = label(s.trim(), text_cap);
    (!s.is_empty()).then_some(s)
}

/// The `a:t` runs under an element, in order.
fn rich_into(e: &El, s: &mut String) {
    for c in e.els() {
        if c.name == "a:t" {
            s.push_str(&c.text());
        } else {
            rich_into(c, s);
        }
    }
}

pub(super) fn truthy(v: &str) -> bool {
    matches!(v.trim(), "1" | "true")
}
