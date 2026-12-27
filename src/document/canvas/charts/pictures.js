// Add Chart Element's items with their pictures (Super's document chart menu): a small chart whose part the item sets is lit. An
// item's command draws its own label (ribbon/menus.jsx ItemEntry), so the menu keeps its checks, keys and reasons.
import { createElement as h } from 'react';
import { ITEMS } from '../../ribbon/spec.mjs';

const A = 'chartDesign.chart.addChartElement';
const TOPS = [[10.5, 11], [15, 8], [19.5, 12], [24, 9.5]]; // the columns: x and top, from y 17
const dots = (y, w = 1.5) => [[11, y, 14, y, w], [16, y, 19, y, w]]; // a legend in a row
const marks = (x) => [[x, 9, x + 1, 9, 1.5], [x, 12, x + 1, 12, 1.5]]; // a legend in a column

/** The lit strokes [x1, y1, x2, y2, width] by item, in a picture of 30 by 22. */
const LIT = {
  'axes.primaryHorizontal': TOPS.map(([x]) => [x - 1, 19.5, x + 1, 19.5, 1]),
  'axes.primaryVertical': [8, 12.5, 17].map((y) => [4, y, 6, y, 1]),
  'axisTitles.primaryHorizontal': [[12, 20, 22.5, 20, 1.5]],
  'axisTitles.primaryVertical': [[2.5, 8, 2.5, 16, 1.5]],
  'chartTitle.none': [],
  'chartTitle.aboveChart': [[9, 3.5, 21, 3.5, 1.5]],
  'dataLabels.none': [],
  'dataLabels.show': TOPS.map(([x, top]) => [x - 0.75, top - 2, x + 0.75, top - 2, 1]),
  'gridlines.primaryMajorHorizontal': [5.5, 11.5, 17.5].map((y) => [7, y, 27, y, 1]),
  'gridlines.primaryMajorVertical': [8.5, 14.5, 20.5, 26.5].map((x) => [x, 6, x, 17, 1]),
  'legend.none': [],
  'legend.right': marks(27),
  'legend.top': dots(3),
  'legend.left': marks(2),
  'legend.bottom': dots(20),
};

const Picture = (lit, on) => h('svg', { width: 30, height: 22, className: 'shrink-0', 'aria-hidden': true, 'data-chart-element': '' },
  h('rect', { x: 0.5, y: 0.5, width: 29, height: 21, rx: 2.5, fill: 'var(--card)', stroke: on ? 'var(--primary)' : 'var(--border)' }),
  TOPS.map(([x, top]) => h('line', { key: x, x1: x, x2: x, y1: 17, y2: top, stroke: 'var(--muted-foreground)', strokeWidth: 3, opacity: 0.4 })),
  lit.map(([x1, y1, x2, y2, w], i) => h('line', { key: `lit${i}`, x1, y1, x2, y2, stroke: 'var(--primary)', strokeWidth: w, strokeLinecap: 'round' })));

/** `rows` (the engine table) with the items above drawing their picture beside their name. */
export const withPictures = (rows) => ({
  ...rows,
  ...Object.fromEntries(Object.entries(LIT).map(([k, lit]) => {
    const id = `${A}.${k}`;
    const row = rows[id];
    return [id, { ...row, label: (ctx) => h('span', { className: 'flex items-center gap-2' }, Picture(lit, row.active(ctx)), ITEMS[id].label) }];
  })),
});
