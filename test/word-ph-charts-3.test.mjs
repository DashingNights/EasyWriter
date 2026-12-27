// ph-charts-3: when a chart row is on (on the engine's own chart, never in the text, and on a Word chart only Convert), the Convert
// row, and the Title and Description boxes.
import assert from 'node:assert/strict';
import test from 'node:test';
import { CHARTS } from '../src/document/canvas/rows/charts.mjs';
import * as S from '../src/document/ribbon/spec.mjs';
import { visibleTabs } from '../src/tooling/ribbon/layout.mjs';

const LEGEND = CHARTS['chartDesign.chart.addChartElement.legend.top'];

test('a selected chart shows Chart Design and Format', () => {
  assert.deepEqual(visibleTabs(S, { chart: true }).filter((t) => t.context).map((t) => t.id), ['chartDesign', 'chartFormat']);
});

test('a chart row in the text is off with Select a chart first., whatever the last chart.get reading says', () => {
  // The chart.get reading stays behind while the Format tab is hidden; the selection is the app's own context.
  const stale = { obj: null, engine: {}, read: () => ({ chart: { kind: 'pie', legend: 'top' }, of: 'super' }) };
  assert.equal(LEGEND.enabled(stale), false);
  assert.equal(LEGEND.reason(stale), 'Select a chart first.');
  const on = { ...stale, obj: { kind: 'chart' } };
  assert.equal(LEGEND.enabled(on), true);
  assert.equal(LEGEND.active(on), true);
});

test('on a Word chart every row but Convert is off, and Convert asks and converts what the dialog answers', async () => {
  const word = { chart: null, of: 'word', canConvert: true };
  const list = [{ id: 4, of: 'super' }, { id: 7, of: 'word', canConvert: true, selected: true }];
  const sent = [];
  const asked = [];
  let answer = null;
  const ctx = { obj: { kind: 'chart' }, read: () => word,
    dialog: async (id, props) => (asked.push([id, props]), answer),
    engine: { query: async (id) => ({ value: id === 'chart.list' ? list : word }), exec: async (id, args) => (sent.push([id, args]), { ok: true }) } };
  assert.equal(LEGEND.enabled(ctx), false);
  assert.match(LEGEND.reason(ctx), /^Convert this chart first/);
  const convert = CHARTS['chartDesign.chart.convert'];
  assert.equal(convert.enabled(ctx), true);
  assert.equal(await convert.run(ctx), false);
  assert.deepEqual(sent, [], 'Cancel changes nothing');
  assert.deepEqual(asked, [['convertCharts', { charts: [list[1]], scope: 'selected', id: undefined }]], 'only the Word charts are listed');
  answer = { scope: 'selected', id: 7 };
  assert.equal(await convert.run(ctx), true);
  assert.deepEqual(sent, [['chart.convert', { scope: 'selected', id: 7 }]]);
  // The engine's own chart has nothing to convert.
  const own = { ...ctx, read: () => ({ chart: { kind: 'pie' }, of: 'super' }) };
  assert.equal(convert.enabled(own), false);
  assert.match(convert.reason(own), /already/);
});

test('the Title box sets the typed text once, and an empty one takes the title away', async () => {
  const sent = [];
  const now = { chart: { kind: 'pie', title: 'Sales', description: null }, of: 'super' };
  const ctx = { obj: { kind: 'chart' }, read: () => now, engine: { query: async () => ({ value: now }), exec: async (id, args) => (sent.push(args.look), { ok: true }) } };
  const [title, description] = ['title', 'description'].map((k) => CHARTS[`chartDesign.chart.${k}`]);
  assert.deepEqual([title.value(ctx), description.value(ctx)], ['Sales', '']);
  assert.equal(await title.run(ctx, ' Sales '), false, 'the same text is no change');
  assert.equal(await title.run(ctx, ''), true);
  assert.equal(await description.run(ctx, 'By month'), true);
  assert.deepEqual(sent, [{ title: '' }, { description: 'By month' }]);
});
