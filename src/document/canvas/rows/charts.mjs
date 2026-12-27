// The Charts package's rows of the Documents engine table: Insert > Chart and the chart's Chart Design and Format tabs on a canvas
// draft. Only this package edits this file. Rows by tooling id in the forms of forms.mjs. A chart row acts on the engine's own
// chart; on a Word chart every one but Convert is off, and Convert draws it again as the engine's own. Pure: node tests load it.
import { MAX_EDIT_CELLS, cellCount } from '../charts/data.mjs';
import { PALETTES, axisOf, isRound, kindOf, layoutLook, typeOf } from '../charts/look.mjs';
import { paneRow } from './smart-art.mjs';

/** The Add Chart Element menu, the parent of the rows below. */
const A = 'chartDesign.chart.addChartElement';
const PICK = 'Select a chart first.';

/** chart.get's answer as the engine holds it now: `chart`, the selected chart's model (null for a Word chart), and `of`. */
const chartNow = async (ctx) => (await ctx.engine.query('chart.get', {}))?.value?.chart ?? null;
const run1 = (ctx, id, args) => Promise.resolve(ctx.engine.exec(id, args)).then((r) => !!r?.ok, () => false);
const setLook = (ctx, look) => run1(ctx, 'chart.look', { look });

/** The chart.get reading the ribbon holds. It stays behind while the contextual tab is hidden, so what is selected comes from the
 * app's own context. */
const reading = (ctx) => (ctx.obj?.kind === 'chart' ? ctx.read('chart.get', {}) : null);
const chartOf = (ctx) => reading(ctx)?.chart;

/** A row that changes the selected chart: `run(ctx, chart, arg)`. `also(ctx)`: a further reason it is off, or null; `active(chart)`:
 * whether the row's state shows; `value(chart)`: what its box holds. */
export const chartRow = (run, also = () => null, active, value) => ({
  run: async (ctx, arg) => {
    const c = await chartNow(ctx);
    return !!c && run(ctx, c, arg);
  },
  enabled: (ctx) => !!ctx.engine && !!chartOf(ctx) && !also(ctx),
  reason: (ctx) => (chartOf(ctx) ? also(ctx) : reading(ctx)?.of === 'word' ? 'Convert this chart first. Then you can change it.' : PICK),
  reads: ['chart.get'],
  ...(active && { active: (ctx) => !!chartOf(ctx) && active(chartOf(ctx)) }),
  ...(value && { value: (ctx) => value(chartOf(ctx) ?? {}) }),
});

/** Asks about the Word charts of the document, `scope` 'selected' (the chart `id`, else the selected one) or 'all', and draws the
 * ones it is told to again as the engine's own, in one undo step. */
export async function convertCharts(ctx, scope, id) {
  const charts = ((await ctx.engine.query('chart.list', {}))?.value ?? []).filter((r) => r.of === 'word');
  const r = charts.length ? await ctx.dialog('convertCharts', { charts, scope, id }) : null;
  if (!r) return false;
  const done = await run1(ctx, 'chart.convert', r);
  if (!done) ctx.toast?.('The chart could not be converted.');
  return done;
}

const roundOnly = (ctx) => (isRound(typeOf(chartOf(ctx))) ? 'Pie and doughnut charts have no axes.' : null);
/** A row that turns a part of the axis Word's Horizontal ('h') or Vertical ('v') names on or off: `is(chart, axis)` reads the
 * part, `set(on)` is chart.look's settings for the axis. */
const axisRow = (which, is, set) => {
  const at = (c) => axisOf(typeOf(c), which);
  return chartRow((ctx, c) => setLook(ctx, { [at(c)]: set(!is(c, at(c))) }), roundOnly, (c) => is(c, at(c)));
};
const axisShown = (which) => axisRow(which, (c, ax) => c.axes[ax].shown, (shown) => ({ shown }));
const axisTitle = (which) => axisRow(which, (c, ax) => !!c.axes[ax].title, (on) => ({ title: on ? 'Axis Title' : '' }));
const axisGrid = (which) => axisRow(which, (c, ax) => c.gridlines[ax].major, (majorGridlines) => ({ majorGridlines }));

const legendAt = (legend) => chartRow((ctx) => setLook(ctx, { legend }), undefined, (c) => c.legend === legend);
/** A row whose box holds the chart's `part` (title or description): the text typed there, none taking it away. Tool search gives no
 * text, so there it asks in a dialog. */
const textRow = (part, heading) => chartRow(async (ctx, c, typed) => {
  const now = c[part] ?? '';
  const text = (typed ?? (await ctx.dialog('chartTitleText', { heading, fields: [{ id: part, label: 'Text', value: now }] }))?.[part])?.trim();
  return text != null && text !== now && setLook(ctx, { [part]: text });
}, undefined, undefined, (c) => c[part] ?? '');

/** Whether the chart's data is too big for a data dialog: says so and refuses. */
const tooBig = (ctx, chart) => {
  if (cellCount(chart) <= MAX_EDIT_CELLS) return false;
  ctx.toast?.('This chart has too many values to edit here.');
  return true;
};

/** The chart's data in dialog `id`, then one chart.editData step; a chart too big for the dialog says so and stays as it is. */
const openData = async (ctx, chart, id = 'chartData') => {
  if (!chart || tooBig(ctx, chart)) return false;
  const r = await ctx.dialog(id, { chart });
  return r ? run1(ctx, 'chart.editData', { data: r }) : false;
};

export const CHARTS = {
  'insert.illustrations.chart': {
    enabled: (ctx) => !!ctx.engine,
    run: async (ctx) => {
      const r = await ctx.dialog('insertChart', {});
      if (!r || !await run1(ctx, 'insert.chart', { kind: r.type })) return false;
      // Word opens its data sheet on the new chart; cancelling it keeps the sample data.
      await openData(ctx, await chartNow(ctx));
      return true;
    },
  },
  'chartDesign.chart.changeChartType': chartRow(async (ctx, c) => {
    const r = await ctx.dialog('changeChartType', { type: typeOf(c) });
    return r?.type && r.type !== typeOf(c) ? setLook(ctx, { kind: kindOf(r.type) }) : false;
  }),
  'chartDesign.chart.switchRowColumn': chartRow((ctx) => run1(ctx, 'chart.switch', {}),
    (ctx) => (typeOf(chartOf(ctx)) === 'scatter' ? 'Scatter charts keep their x values in the first column.' : null)),
  'chartDesign.chart.editData': chartRow((ctx, c) => openData(ctx, c)),
  'chartDesign.chart.selectData': chartRow((ctx, c) => openData(ctx, c, 'selectDataSource')),

  'chartDesign.chart.convert': {
    run: (ctx) => convertCharts(ctx, 'selected'),
    enabled: (ctx) => !!ctx.engine && reading(ctx)?.of === 'word',
    reason: (ctx) => (chartOf(ctx) ? 'You can change this chart already.' : PICK),
    reads: ['chart.get'],
  },
  'pictures.convertAllCharts': {
    run: (ctx) => convertCharts(ctx, 'all'),
    enabled: (ctx) => !!ctx.engine && !!ctx.stateOf('chart.convert')?.enabled,
    reason: () => 'This document has no charts to convert.',
    reads: ['chart.convert'],
  },
  'chartDesign.chart.title': textRow('title', 'Chart Title'),
  'chartDesign.chart.description': textRow('description', 'Chart Description'),
  'chartFormat.accessibility.altText': paneRow('altText', { need: (ctx) => !!ctx.obj, reason: PICK }),

  // ---- Add Chart Element, Quick Layout and Change Colors (ph-charts-2)
  [A]: chartRow(() => true),
  [`${A}.axes.primaryHorizontal`]: axisShown('h'),
  [`${A}.axes.primaryVertical`]: axisShown('v'),
  [`${A}.axisTitles.primaryHorizontal`]: axisTitle('h'),
  [`${A}.axisTitles.primaryVertical`]: axisTitle('v'),
  [`${A}.axisTitles.moreAxisTitleOptions`]: chartRow((ctx, c) => axisTitleText(ctx, c), (ctx) => {
    const axes = chartOf(ctx)?.axes;
    return roundOnly(ctx) ?? (axes?.category.title || axes?.value.title ? null : 'Turn on an axis title first.');
  }),
  [`${A}.chartTitle.none`]: chartRow((ctx) => setLook(ctx, { title: '' }), undefined, (c) => !c.title),
  [`${A}.chartTitle.aboveChart`]: chartRow((ctx, c) => setLook(ctx, { title: c.title ?? 'Chart Title' }), undefined, (c) => !!c.title),
  [`${A}.chartTitle.moreTitleOptions`]: chartRow((ctx, c) => chartTitleText(ctx, c),
    (ctx) => (chartOf(ctx)?.title ? null : 'Turn on the chart title first.')),
  [`${A}.dataLabels.none`]: chartRow((ctx) => setLook(ctx, { labels: 'hidden' }), undefined, (c) => c.labels === 'hidden'),
  [`${A}.dataLabels.show`]: chartRow((ctx) => setLook(ctx, { labels: 'values' }), undefined, (c) => c.labels === 'values'),
  [`${A}.gridlines.primaryMajorHorizontal`]: axisGrid('v'),
  [`${A}.gridlines.primaryMajorVertical`]: axisGrid('h'),
  [`${A}.legend.none`]: legendAt('hidden'),
  [`${A}.legend.right`]: legendAt('right'),
  [`${A}.legend.top`]: legendAt('top'),
  [`${A}.legend.left`]: legendAt('left'),
  [`${A}.legend.bottom`]: legendAt('bottom'),
  'chartDesign.chart.quickLayout': chartRow((ctx, c, id) => {
    const look = layoutLook(c, id);
    return !!look && setLook(ctx, look);
  }),
  'chartDesign.chart.changeColors': chartRow((ctx, _, id) => {
    const p = PALETTES.find((x) => x.id === id);
    return !!p && setLook(ctx, { palette: p.palette });
  }),
};

/** Chart Title's text box: the title's text, an empty one as no title. */
async function chartTitleText(ctx, c) {
  const r = await ctx.dialog('chartTitleText', { heading: 'Chart Title', fields: [{ id: 'title', label: 'Title text', value: c.title ?? '' }] });
  return r ? setLook(ctx, { title: r.title?.trim() ? r.title : '' }) : false;
}

/** Axis Title's text boxes: one per axis title that is on, each named by the axis Word's Horizontal and Vertical name. */
async function axisTitleText(ctx, c) {
  const h = axisOf(typeOf(c), 'h');
  const fields = ['category', 'value'].filter((ax) => c.axes[ax].title)
    .map((ax) => ({ id: ax, label: ax === h ? 'Horizontal axis title' : 'Vertical axis title', value: c.axes[ax].title }));
  const r = await ctx.dialog('chartTitleText', { heading: 'Axis Title', fields });
  return r ? setLook(ctx, Object.fromEntries(fields.map((f) => [f.id, { title: r[f.id]?.trim() ? r[f.id] : '' }]))) : false;
}
