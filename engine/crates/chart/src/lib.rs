//! Super's own charts: the chart model and what Excel's chart parts can hold (both
//! in `ew_doc::chart` and re-exported here), and the layout and drawing of each boilerplate kind in a look derived from
//! shadcn's charts, in the app's theme. Pure: a chart and a size in, a display list out. Nothing here knows sheets, documents
//! or files.

mod cartesian;
mod layout;
mod paint;
mod polar;
mod scale;
mod stack;
mod text;
mod theme;

pub use layout::{
    Anchor, Edge, Fill, Ink, Layout, Mark, TextMark, Turn, card, layout, layout_with, padding,
};
pub use paint::{draw, draw_card, draw_with, paint};
pub use scale::{Ticks, intervals_for, nice_ticks, reaches_zero};
pub use stack::{Span, stack};
/// The chart model lives in ew-doc, shared with documents; every path it had here still names the same item.
pub use ew_doc::chart::{
    Axes, Axis, Beyond, Blanks, Chart, DESKTOP, ExcelPlot, Extra, Grid, Gridlines, Grouping, Kind,
    Labels, Legend, MOBILE, MONTHS, Markers, Palette, Series,
};
pub use text::{
    Codes, Font, Inter, Measure, NoFormats, Numbers, Weight, fit, tick_label, value_label,
};
pub use theme::{ChartTheme, Tint};
