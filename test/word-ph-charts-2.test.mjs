// ph-charts-2: the chart look's helpers, its Quick Layout and Change Colors sets, and the rows and menu they land in. Expected
// values come from Word's Chart tabs (docs/plans/word/briefs/ph-charts-2.md) and the engine's chart model
// (engine/crates/doc/src/chart/model.rs), never from a run of the code.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import { COLORS, LAYOUTS, PALETTES, ROUND_LAYOUTS, axisOf, kindOf, layoutLook, typeOf } from '../src/document/canvas/charts/look.mjs';
import { CHARTS } from '../src/document/canvas/rows/charts.mjs';
import { formOf } from '../src/document/canvas/rows/forms.mjs';
import * as S from '../src/document/ribbon/spec.mjs';

const A = 'chartDesign.chart.addChartElement';
const IDS = [A, 'chartDesign.chart.quickLayout', 'chartDesign.chart.changeColors'];

const ACE_SUBS = {
  axes: ['primaryHorizontal', 'primaryVertical'],
  axisTitles: ['primaryHorizontal', 'primaryVertical', 'moreAxisTitleOptions'],
  chartTitle: ['none', 'aboveChart', 'moreTitleOptions'],
  dataLabels: ['none', 'show'],
  gridlines: ['primaryMajorHorizontal', 'primaryMajorVertical'],
  legend: ['none', 'right', 'top', 'left', 'bottom'],
};

/** A new chart of type `type` as chart.get gives it. */
const chart = (type, more = {}) => ({ kind: kindOf(type), title: null, legend: 'bottom', labels: 'hidden', palette: 'theme',
  axes: { category: { title: null, shown: true }, value: { title: null, shown: true } },
  gridlines: { category: { major: false, minor: false }, value: { major: true, minor: false } }, ...more });

test('typeOf reads a chart\'s type id back from the kind the model stores', () => {
  assert.equal(typeOf({ kind: { column: 'stacked' } }), 'stackedColumn');
  assert.equal(typeOf({ kind: { line: 'shown' } }), 'lineMarkers');
  assert.equal(typeOf({ kind: 'pie' }), 'pie');
  assert.equal(typeOf(null), undefined);
});

test('axisOf names the axis Word calls Horizontal and Vertical', () => {
  // A column chart lies upright: its category axis is horizontal, its value axis vertical. A bar chart lies the other way.
  assert.deepEqual([axisOf('column', 'h'), axisOf('column', 'v')], ['category', 'value']);
  assert.deepEqual([axisOf('stackedBar', 'h'), axisOf('stackedBar', 'v')], ['value', 'category']);
  // A scatter chart's x axis is its category axis.
  assert.deepEqual([axisOf('scatter', 'h'), axisOf('scatter', 'v')], ['category', 'value']);
});

test('layoutLook gives Word\'s Quick Layouts as one chart.look', () => {
  const two = layoutLook(chart('column', { title: 'Sales' }), 'layout2');
  assert.deepEqual([two.title, two.legend, two.labels, two.value.shown, two.value.majorGridlines], ['Sales', 'top', 'values', false, false]);
  assert.equal(layoutLook(chart('column', { title: 'Sales' }), 'layout4').title, '', 'an empty title takes it away');
  // A layout turns an axis title on; one already named keeps its name.
  const named = chart('column');
  named.axes.category.title = 'Months';
  const seven = layoutLook(named, 'layout7');
  assert.deepEqual([seven.category.title, seven.value.title, seven.category.majorGridlines], ['Months', 'Axis Title', true]);
  assert.equal(layoutLook(chart('column'), 'nope'), null);
  assert.equal(LAYOUTS.length, 11);
  assert.equal(ROUND_LAYOUTS.length, 4);
  // A pie chart has the round layouts, not the eleven.
  const pie = layoutLook(chart('pie', { title: 'Share' }), 'layout2');
  assert.deepEqual([pie.title, pie.legend, pie.labels], ['Share', 'top', 'values']);
  assert.equal(layoutLook(chart('pie'), 'layout5'), null);
});

test('PALETTES are the engine\'s own colours and a shade of each, in the colours the engine draws', () => {
  const rs = fs.readFileSync(new URL('../engine/crates/chart/src/theme.rs', import.meta.url), 'utf8');
  const light = rs.slice(rs.indexOf('pub const LIGHT')).match(/colors: \[([\s\S]*?)\]/)[1];
  const drawn = [...light.matchAll(/Rgb\(0x(..), 0x(..), 0x(..)\)/g)].map((m) => `#${m[1]}${m[2]}${m[3]}`);
  assert.deepEqual(COLORS, drawn);
  assert.deepEqual(PALETTES.map((p) => p.palette), ['theme', ...[0, 1, 2, 3, 4].map((n) => ({ monochrome: n }))]);
  // theme.rs: the last of four entries of the second set is Rgb(191, 229, 226).
  assert.equal(PALETTES[2].colors.at(-1), 'rgb(191 229 226)');
});

test('the three ids are out of the placeholders and in the spec', () => {
  for (const id of IDS) {
    const control = S.CONTROLS[id] ?? S.ITEMS[id];
    assert.ok(control, `${id} is in the spec`);
    assert.equal(control.needs, undefined, `${id} has no needs`);
  }
});

test('Add Chart Element holds the parts a chart has and every leaf resolves', () => {
  assert.deepEqual(S.MENUS[A].map((e) => e.item.split('.').pop()), Object.keys(ACE_SUBS));
  for (const [k, leaves] of Object.entries(ACE_SUBS)) {
    assert.deepEqual(S.MENUS[`${A}.${k}`].map((e) => e.item), leaves.map((leaf) => `${A}.${k}.${leaf}`), k);
    for (const leaf of leaves) assert.ok(S.ITEMS[`${A}.${k}.${leaf}`], `${A}.${k}.${leaf}`);
  }
  // The two text box items open their dialog.
  assert.equal(S.ITEMS[`${A}.axisTitles.moreAxisTitleOptions`].dialog, 'chartTitleText');
  assert.equal(S.ITEMS[`${A}.chartTitle.moreTitleOptions`].dialog, 'chartTitleText');
});

test('every entry of the menu has its row and no other', () => {
  const leaves = Object.entries(ACE_SUBS).flatMap(([k, ids]) => ids.map((leaf) => `${A}.${k}.${leaf}`));
  assert.deepEqual(Object.keys(CHARTS).filter((id) => id.startsWith(`${A}.`)).sort(), leaves.sort());
  for (const id of leaves) assert.equal(formOf(CHARTS[id]), 'spec', id);
});

test('an axis row turns the part of the axis Word names on and off with one chart.look', async () => {
  const c = chart('bar');
  const sent = [];
  const ctx = { obj: { kind: 'chart' }, read: () => ({ chart: c, of: 'super' }),
    engine: { query: async () => ({ value: { chart: c, of: 'super' } }), exec: async (id, args) => (sent.push([id, args]), { ok: true }) } };
  const row = CHARTS[`${A}.gridlines.primaryMajorVertical`];
  // A bar chart's vertical gridlines stand on its horizontal axis, the value axis, whose major ones a new chart shows.
  assert.deepEqual([row.enabled(ctx), row.active(ctx)], [true, true]);
  assert.equal(await row.run(ctx), true);
  assert.deepEqual(sent, [['chart.look', { look: { value: { majorGridlines: false } } }]]);
});
