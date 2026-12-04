//! Where every part of a chart goes: the card, the title block, the legend and the plot, as marks that name a colour's role
//! but no colour (the theme gives it when [`crate::paint`] draws them). Sizes are shadcn's CSS pixels at 0.75 pt each
//! ("The look").

use kurbo::{BezPath, Rect, RoundedRect, Shape, Size};

use crate::scale::Ticks;
use crate::text::{ASCENT, Font, LINE, Measure, NoFormats, Numbers, Weight, fit};
use crate::{cartesian, polar};
use ew_doc::chart::{Blanks, Chart, Kind, Legend, Palette};

/// The card's corner (`rounded-xl`, 14 px) and edge (1 px).
pub const CARD_RADIUS: f64 = 10.5;
pub const CARD_EDGE: f64 = 0.75;
/// The card's padding (`p-6`, 24 px), at most; a small chart has a tenth of its shorter side, 6 pt at least.
pub const PAD: f64 = 18.0;
const PAD_LEAST: f64 = 6.0;
const PAD_SHARE: f64 = 0.1;
/// The title (16 px, `font-semibold`), the description (14 px) and the gap between them (6 px).
pub const TITLE: Font = Font {
    size: 12.0,
    weight: Weight::SemiBold,
};
pub const DESCRIPTION: Font = Font::regular(10.5);
pub const DESCRIPTION_GAP: f64 = 4.5;
/// The axes', the legend's and the labels' text (`text-xs`, 12 px).
pub const SMALL: Font = Font::regular(9.0);
/// The legend: a 6 pt dot (`h-2 w-2`) with a 1.5 pt corner, 4.5 pt to its name (`gap-1.5`), 12 pt between entries
/// (`gap-4`), 9 pt from the plot (`pt-3`).
pub const DOT: f64 = 6.0;
pub const DOT_RADIUS: f64 = 1.5;
pub const DOT_GAP: f64 = 4.5;
pub const ENTRY_GAP: f64 = 12.0;
pub const LEGEND_MARGIN: f64 = 9.0;
/// The most of the room's width a side legend takes.
const SIDE_LEGEND_SHARE: f64 = 0.3;

/// The role a mark's colour plays; [`crate::ChartTheme`] gives each its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// Palette entry n.
    Color(usize),
    Card,
    Border,
    Grid,
    Text,
    Muted,
}

/// A fill in an ink at an opacity (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    pub ink: Ink,
    pub alpha: f32,
}

/// An outline in an ink, `width` points wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub ink: Ink,
    pub width: f64,
}

/// Which point of a text its `x` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

/// Bottom to top (a vertical axis's title) or across.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Across,
    Up,
}

/// One line of text. Across, (`x`, `baseline`) is the anchor on the baseline; turned up, the text runs up from there.
#[derive(Clone, Debug, PartialEq)]
pub struct TextMark {
    pub text: String,
    pub x: f64,
    pub baseline: f64,
    pub anchor: Anchor,
    pub font: Font,
    pub ink: Ink,
    pub turn: Turn,
}

/// One thing drawn, in chart points from the top left.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Shape {
        path: BezPath,
        fill: Option<Fill>,
        edge: Option<Edge>,
    },
    Text(TextMark),
}

impl Mark {
    pub(crate) fn fill(path: BezPath, ink: Ink, alpha: f32) -> Mark {
        Mark::Shape {
            path,
            fill: Some(Fill { ink, alpha }),
            edge: None,
        }
    }

    pub(crate) fn line(path: BezPath, ink: Ink, width: f64) -> Mark {
        Mark::Shape {
            path,
            fill: None,
            edge: Some(Edge { ink, width }),
        }
    }

    pub(crate) fn text(
        text: String,
        (x, baseline): (f64, f64),
        anchor: Anchor,
        font: Font,
        ink: Ink,
    ) -> Mark {
        Mark::Text(TextMark {
            text,
            x,
            baseline,
            anchor,
            font,
            ink,
            turn: Turn::Across,
        })
    }
}

/// A chart laid out in a size: its plot area, the value axis's ticks (none for a pie) and its marks, back to front.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub size: Size,
    pub plot: Rect,
    pub ticks: Option<Ticks>,
    pub palette: Palette,
    /// How many palette entries are in use (a monochrome set spreads its shades over them).
    pub colors: usize,
    pub marks: Vec<Mark>,
}

/// The baseline of a line of `font` whose box is centred on `y`.
pub(crate) fn centred(y: f64, font: Font) -> f64 {
    y + font.size * (ASCENT - LINE / 2.0)
}

/// The card's padding for a chart of `size`.
pub fn padding(size: Size) -> f64 {
    (size.width.min(size.height) * PAD_SHARE).clamp(PAD_LEAST, PAD)
}

/// Lay `chart` out in `size` points, measuring text with `measure`. Axis labels with a number format are written as the chart
/// writes numbers; `layout_with` writes them in their formats.
pub fn layout(chart: &Chart, size: Size, measure: &impl Measure) -> Layout {
    layout_with(chart, size, measure, &NoFormats)
}

/// `layout`, with the axes' labels written in their number formats by `numbers`.
pub fn layout_with(
    chart: &Chart,
    size: Size,
    measure: &impl Measure,
    numbers: &dyn Numbers,
) -> Layout {
    let zeroed;
    let chart = if chart.blanks == Blanks::Zero {
        zeroed = blanks_as_zero(chart);
        &zeroed
    } else {
        chart
    };
    let card = Rect::from_origin_size((0.0, 0.0), size);
    let mut marks = vec![Mark::Shape {
        path: RoundedRect::from_rect(card.inset(-CARD_EDGE / 2.0), CARD_RADIUS).to_path(0.1),
        fill: Some(Fill {
            ink: Ink::Card,
            alpha: 1.0,
        }),
        edge: Some(Edge {
            ink: Ink::Border,
            width: CARD_EDGE,
        }),
    }];
    let pad = padding(size);
    let mut room = card.inset(-pad);
    // The title and the legend go after the plot's marks, which they never overlap: the plot's grid stays first.
    let mut chrome = Vec::new();
    head(chart, &mut room, pad, measure, &mut chrome);
    let entries = entries(chart);
    legend(chart.legend, &entries, &mut room, measure, &mut chrome);
    let room = Rect::new(room.x0, room.y0, room.x1.max(room.x0), room.y1.max(room.y0));
    let (plot, ticks) = match chart.kind {
        Kind::Pie | Kind::Doughnut => (polar::pie(chart, room, measure, &mut marks), None),
        Kind::Radar => {
            let (plot, ticks) = polar::radar(chart, room, measure, &mut marks);
            // ponytail: a radar's value labels and minor rings are not drawn (it has none today); its value axis's major
            // gridlines are the rings and its category axis's labels the names at the spokes' ends.
            (plot, Some(ticks))
        }
        Kind::Column(_) | Kind::Bar(_) | Kind::Line(_) | Kind::Area(_) | Kind::Scatter => {
            let (plot, ticks) = cartesian::place(chart, room, measure, numbers, &mut marks);
            (plot, Some(ticks))
        }
    };
    marks.extend(chrome);
    Layout {
        size,
        plot,
        ticks,
        palette: chart.palette,
        colors: entries.len(),
        marks,
    }
}

/// `chart` with each blank value as 0 (Hidden and Empty Cells' Zero).
fn blanks_as_zero(chart: &Chart) -> Chart {
    let mut out = chart.clone();
    for s in &mut out.series {
        for v in &mut s.values {
            v.get_or_insert(0.0);
        }
    }
    out
}

/// A card for a chart Super does not draw (a kind read from a file that has no boilerplate): the card, `name` in the title's font and
/// `note` under it in the muted text, both centred and each cut to the room's width.
pub fn card(name: &str, note: &str, size: Size, measure: &impl Measure) -> Layout {
    let rect = Rect::from_origin_size((0.0, 0.0), size);
    let mut marks = vec![Mark::Shape {
        path: RoundedRect::from_rect(rect.inset(-CARD_EDGE / 2.0), CARD_RADIUS).to_path(0.1),
        fill: Some(Fill {
            ink: Ink::Card,
            alpha: 1.0,
        }),
        edge: Some(Edge {
            ink: Ink::Border,
            width: CARD_EDGE,
        }),
    }];
    let room = rect.inset(-padding(size));
    let block = TITLE.line() + DESCRIPTION_GAP + DESCRIPTION.line();
    let top = room.center().y - block / 2.0;
    let lines = [
        (name, TITLE, Ink::Text, top),
        (
            note,
            DESCRIPTION,
            Ink::Muted,
            top + TITLE.line() + DESCRIPTION_GAP,
        ),
    ];
    for (text, font, ink, y) in lines {
        if let Some(shown) = fit(text, room.width().max(0.0), font, measure) {
            marks.push(Mark::text(
                shown,
                (room.center().x, y + font.size * ASCENT),
                Anchor::Middle,
                font,
                ink,
            ));
        }
    }
    Layout {
        size,
        plot: room,
        ticks: None,
        palette: Palette::Theme,
        colors: 0,
        marks,
    }
}

/// The title and the description at the top left, each cut to the room's width; the room then starts a padding under them.
fn head(chart: &Chart, room: &mut Rect, pad: f64, measure: &impl Measure, marks: &mut Vec<Mark>) {
    let mut y = room.y0;
    let mut any = false;
    let lines = [
        (&chart.title, TITLE, Ink::Text),
        (&chart.description, DESCRIPTION, Ink::Muted),
    ];
    for (text, font, ink) in lines {
        let Some(text) = text.as_deref().filter(|t| !t.trim().is_empty()) else {
            continue;
        };
        if any {
            y += DESCRIPTION_GAP;
        }
        if let Some(shown) = fit(text, room.width(), font, measure) {
            marks.push(Mark::text(
                shown,
                (room.x0, y + font.size * ASCENT),
                Anchor::Start,
                font,
                ink,
            ));
        }
        y += font.line();
        any = true;
    }
    if any {
        room.y0 = y + pad;
    }
}

/// The legend's entries: a pie's categories, else the series, each with its palette entry.
pub(crate) fn entries(chart: &Chart) -> Vec<(String, usize)> {
    match chart.kind {
        Kind::Pie | Kind::Doughnut => (0..chart.points())
            .map(|j| {
                let name = chart
                    .categories
                    .get(j)
                    .cloned()
                    .unwrap_or_else(|| (j + 1).to_string());
                (name, j)
            })
            .collect(),
        _ => chart
            .series
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let name = if s.name.is_empty() {
                    format!("Series{}", i + 1)
                } else {
                    s.name.clone()
                };
                (name, s.color.unwrap_or(i))
            })
            .collect(),
    }
}

/// One legend entry: a dot and a name, from `x` on the line whose box starts at `top`.
fn entry(name: String, color: usize, (x, top): (f64, f64), marks: &mut Vec<Mark>) {
    let dot_top = top + (SMALL.line() - DOT) / 2.0;
    let dot = RoundedRect::new(x, dot_top, x + DOT, dot_top + DOT, DOT_RADIUS);
    marks.push(Mark::fill(dot.to_path(0.1), Ink::Color(color), 1.0));
    marks.push(Mark::text(
        name,
        (x + DOT + DOT_GAP, top + SMALL.size * ASCENT),
        Anchor::Start,
        SMALL,
        Ink::Text,
    ));
}

/// Lay out the legend at its side of the room and take its place from the room.
fn legend(
    at: Legend,
    entries: &[(String, usize)],
    room: &mut Rect,
    measure: &impl Measure,
    marks: &mut Vec<Mark>,
) {
    if at == Legend::Hidden || entries.is_empty() {
        return;
    }
    let mark = DOT + DOT_GAP;
    match at {
        Legend::Top | Legend::Bottom => {
            let room_w = room.width();
            let sized: Vec<(String, usize, f64)> = entries
                .iter()
                .filter_map(|(name, c)| {
                    let shown = fit(name, room_w - mark, SMALL, measure)?;
                    let w = mark + measure.width(&shown, SMALL);
                    Some((shown, *c, w))
                })
                .collect();
            let rows = rows(&sized, room_w);
            let height = rows.len() as f64 * SMALL.line();
            let top = if at == Legend::Top {
                room.y0
            } else {
                room.y1 - height
            };
            for (r, row) in rows.iter().enumerate() {
                let width: f64 = row.iter().map(|&i| sized[i].2).sum::<f64>()
                    + ENTRY_GAP * (row.len() - 1) as f64;
                let mut x = room.x0 + (room_w - width) / 2.0;
                for &i in row {
                    let (name, c, w) = &sized[i];
                    entry(name.clone(), *c, (x, top + r as f64 * SMALL.line()), marks);
                    x += w + ENTRY_GAP;
                }
            }
            if at == Legend::Top {
                room.y0 += height + LEGEND_MARGIN;
            } else {
                room.y1 -= height + LEGEND_MARGIN;
            }
        }
        Legend::Left | Legend::Right => {
            let most = room.width() * SIDE_LEGEND_SHARE;
            let sized: Vec<(String, usize)> = entries
                .iter()
                .filter_map(|(name, c)| Some((fit(name, most - mark, SMALL, measure)?, *c)))
                .collect();
            // ponytail: entries past the room's height are left out; two columns come when a long legend needs them.
            let fits = ((room.height() / SMALL.line()).floor() as usize).min(sized.len());
            let width = sized[..fits]
                .iter()
                .map(|(name, _)| mark + measure.width(name, SMALL))
                .fold(0.0, f64::max);
            let top = room.y0 + (room.height() - fits as f64 * SMALL.line()) / 2.0;
            let x = if at == Legend::Left {
                room.x0
            } else {
                room.x1 - width
            };
            for (r, (name, c)) in sized.into_iter().take(fits).enumerate() {
                entry(name, c, (x, top + r as f64 * SMALL.line()), marks);
            }
            if at == Legend::Left {
                room.x0 += width + LEGEND_MARGIN;
            } else {
                room.x1 -= width + LEGEND_MARGIN;
            }
        }
        Legend::Hidden => {}
    }
}

/// Entries of the given widths in rows no wider than `width`, each row holding at least one.
fn rows(sized: &[(String, usize, f64)], width: f64) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (i, (_, _, w)) in sized.iter().enumerate() {
        match rows.last_mut() {
            Some(row) if used + ENTRY_GAP + w <= width => {
                row.push(i);
                used += ENTRY_GAP + w;
            }
            _ => {
                rows.push(vec![i]);
                used = *w;
            }
        }
    }
    rows
}
