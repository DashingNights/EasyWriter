// ph-charts-2: the Chart Design tab's galleries on a canvas draft. Quick Layout previews the chart's own type with the layout.
import { createElement as h } from 'react';
import { both } from '../../../tooling/engine-provider.mjs';
import { LAYOUTS, PALETTES, ROUND_LAYOUTS, isRound, typeOf } from './look.mjs';
import { ChartThumb } from './thumb.jsx';

/** The selected chart, or null (the gallery draws nothing without one). */
const chartOf = (ctx) => ctx.read('chart.get', {})?.chart ?? null;

const swatches = (colors) => h('span', { className: 'flex gap-0.5' },
  colors.map((c, i) => h('span', { key: i, style: { background: c }, className: 'size-2.5' })));

export const CHART_GALLERIES = {
  'chartDesign.chart.quickLayout': both((ctx) => {
    const type = typeOf(chartOf(ctx));
    if (!type) return [];
    return (isRound(type) ? ROUND_LAYOUTS : LAYOUTS).map((l) => ({ id: l.id, label: l.label, preview: h(ChartThumb, { type, opts: l }) }));
  }),
  'chartDesign.chart.changeColors': both((ctx) => {
    const c = chartOf(ctx);
    if (!c) return [];
    return PALETTES.map((p) => ({
      id: p.id, label: p.label, group: p.group, preview: swatches(p.colors),
      active: JSON.stringify(c.palette) === JSON.stringify(p.palette),
    }));
  }),
};
