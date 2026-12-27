// ph-charts-2: a chart's look (docs/plans/word/briefs/ph-charts-2.md, "The look") as the canvas rows, galleries and previews read
// it, on the engine's chart model (engine/crates/doc/src/chart/model.rs). chart.get gives a chart's `kind`, `title`, `legend`,
// `labels`, `palette`, `axes` and `gridlines`; chart.look takes the ones to change. Pure: node tests load it.

/** Each chart type's id, as insert.chart takes it, and the `kind` the model stores. */
const KINDS = {
  column: { column: 'standard' }, stackedColumn: { column: 'stacked' }, percentColumn: { column: 'percent' },
  bar: { bar: 'standard' }, stackedBar: { bar: 'stacked' }, percentBar: { bar: 'percent' },
  line: { line: 'hidden' }, lineMarkers: { line: 'shown' },
  area: { area: 'standard' }, stackedArea: { area: 'stacked' }, percentArea: { area: 'percent' },
  pie: 'pie', doughnut: 'doughnut', scatter: 'scatter', radar: 'radar',
};
export const kindOf = (type) => KINDS[type];
/** The type id of `chart`, or undefined with no chart. */
export const typeOf = (chart) => Object.keys(KINDS).find((id) => JSON.stringify(KINDS[id]) === JSON.stringify(chart?.kind));

export const isRound = (t) => t === 'pie' || t === 'doughnut';

/** Which axis Word's Horizontal ('h') or Vertical ('v') names: 'category' or 'value'. A bar chart lies on its side. */
export const axisOf = (t, which) => ((which === 'h') === /bar$/i.test(t) ? 'value' : 'category');

/** The colours the engine draws a chart in (engine/crates/chart/src/theme.rs, ChartTheme::LIGHT). */
export const COLORS = ['#f54900', '#009689', '#104e64', '#ffb900', '#fe9a00'];
/** A monochrome set runs from its colour to three quarters of the way to white (ChartTheme::color). */
const shades = (hex) => [0, 1, 2, 3, 4].map((i) => {
  const ch = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
  return `rgb(${ch.map((v) => Math.round(v + (255 - v) * 0.75 * (i / 4))).join(' ')})`;
});

/** The Change Colors sets: `palette` as chart.look takes it, and the colours to show for it. */
export const PALETTES = [
  { id: 'colorful1', label: 'Colorful Palette 1', group: 'Colorful', palette: 'theme', colors: COLORS },
  ...COLORS.map((c, i) => ({ id: `mono${i + 1}`, label: `Monochromatic Palette ${i + 1}`, group: 'Monochromatic', palette: { monochrome: i }, colors: shades(c) })),
];

/** Word's Quick Layout presets for every type but pie and doughnut: `title` shows a title, `legend` its place (none when
 * absent), `labels` the data labels, and the rest the axes, axis titles and gridlines that differ from a new chart's. */
export const LAYOUTS = [
  { id: 'layout1', label: 'Layout 1', title: true, legend: 'right' },
  { id: 'layout2', label: 'Layout 2', title: true, legend: 'top', labels: true, noValGrid: true, noValAxis: true },
  { id: 'layout3', label: 'Layout 3', title: true, legend: 'bottom' },
  { id: 'layout4', label: 'Layout 4', legend: 'bottom', labels: true, noValGrid: true },
  { id: 'layout5', label: 'Layout 5', title: true, valTitle: true },
  { id: 'layout6', label: 'Layout 6', title: true, legend: 'right', valTitle: true },
  { id: 'layout7', label: 'Layout 7', legend: 'right', catGrid: true, catTitle: true, valTitle: true },
  { id: 'layout8', label: 'Layout 8', title: true, noValGrid: true, catTitle: true, valTitle: true },
  { id: 'layout9', label: 'Layout 9', title: true, legend: 'right', catTitle: true, valTitle: true },
  { id: 'layout10', label: 'Layout 10', title: true, legend: 'right', labels: true },
  { id: 'layout11', label: 'Layout 11', legend: 'right' },
];

/** Pie and doughnut charts' Quick Layouts. */
export const ROUND_LAYOUTS = [
  { id: 'layout1', label: 'Layout 1', title: true, labels: true },
  { id: 'layout2', label: 'Layout 2', title: true, legend: 'top', labels: true },
  { id: 'layout3', label: 'Layout 3', legend: 'bottom' },
  { id: 'layout4', label: 'Layout 4', labels: true },
];

/** A title as chart.look takes it: the one there is, else `name`, or an empty text, which takes it away. */
const title = (on, now, name) => (on ? now ?? name : '');

/** chart.look's `look` for Quick Layout `id` on `chart`, or null for an unknown id. */
export const layoutLook = (chart, id) => {
  const l = (isRound(typeOf(chart)) ? ROUND_LAYOUTS : LAYOUTS).find((x) => x.id === id);
  return l ? {
    title: title(l.title, chart.title, 'Chart Title'),
    legend: l.legend ?? 'hidden',
    labels: l.labels ? 'values' : 'hidden',
    category: { shown: true, title: title(l.catTitle, chart.axes.category.title, 'Axis Title'), majorGridlines: !!l.catGrid },
    value: { shown: !l.noValAxis, title: title(l.valTitle, chart.axes.value.title, 'Axis Title'), majorGridlines: !l.noValGrid },
  } : null;
};
