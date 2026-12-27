// Diagrams on a canvas draft: the Choose a Diagram dialog, the Text Pane, the Layouts and Change Colors galleries and the page
// layer the rows use. src/document/wp/index.js is frozen, so src/document/canvas/index.js spreads SMART_ART_PARTS into its module.
import { createElement as h } from 'react';
import { clickHooks } from '../../../engine/input/pointer.js';
import { both } from '../../../tooling/engine-provider.mjs';
import { THEME } from '../../defaults.mjs';
import { registerOverlay } from '../overlay.jsx';
import { ChooseDialog, ICONS } from './ChooseDialog.jsx';
import { COLORS, LAYOUTS, PICTURE_TILES, SHAPE_CHOICES, STYLES } from './layouts.mjs';
import { ShapesLayer } from './ShapesLayer.jsx';
import { diagramOf, pickItem } from './state.mjs';
import { TextPane } from './TextPane.jsx';

/** Colour variants: small squares in a row, the theme's colour for each slot. */
const Swatches = ({ slots }) => h('span', { className: 'flex gap-0.5' },
  slots.map((s) => h('span', { key: s, className: 'size-3', style: { background: THEME.colors[s] } })));

// The size is a style: a menu item sets its pictures' width and height to an icon's by class.
const Drawing = (children) => h('svg', { viewBox: '0 0 40 24', style: { width: 40, height: 24 }, className: 'shrink-0', 'aria-hidden': true }, children);
/** A picture layout drawn for four items: the picture boxes in a tint, each text box as two lines. */
const LayoutDrawing = ({ pictures, texts }) => Drawing([
  ...pictures.map(([x, y, width, height], i) => h('rect', { key: `p${i}`, x, y, width, height, fill: THEME.colors.accent1, fillOpacity: 0.5 })),
  ...texts.flatMap(([x, y, width], i) => [width, width * 0.6].map((w, k) => h('rect', { key: `t${i}${k}`, x, y: y + k * 1.3, width: w, height: 0.7, fill: '#9ca3af' }))),
]);
/** A box as diagram style `id` draws it: its white edge, or its shading and the shadow under it. */
const StyleDrawing = (id) => {
  const fill = THEME.colors.accent1;
  const box = { x: 4, y: 4, width: 32, height: 16, rx: 2 };
  if (id === 'simpleFill' || id === 'whiteOutline') return Drawing(h('rect', { ...box, fill, stroke: 'white', strokeWidth: id === 'simpleFill' ? 1 : 2.5 }));
  return Drawing([
    id === 'intenseEffect' && h('rect', { key: 's', ...box, x: 5, y: 5.5, fill: 'black', fillOpacity: 0.35 }),
    h('rect', { key: 'w', ...box, fill: 'white' }),
    h('defs', { key: 'd' }, h('linearGradient', { id: `diagram-${id}`, x1: 0, y1: 0, x2: 0, y2: 1 },
      h('stop', { offset: 0, stopColor: fill, stopOpacity: id === 'subtleEffect' ? 0.7 : 0.55 }), h('stop', { offset: 1, stopColor: fill }))),
    h('rect', { key: 'b', ...box, fill: `url(#diagram-${id})` }),
  ]);
};
const layoutPicture = (l, className) => (PICTURE_TILES[l.id] ? LayoutDrawing(PICTURE_TILES[l.id]) : h(ICONS[l.icon], { className }));
/** A layout's tile in the ribbon and the menu: its picture over its name. */
const named = (picture, label) => h('span', { className: 'flex w-full min-w-0 flex-col items-center gap-0.5 text-center text-[11px] leading-tight' },
  h('span', { className: 'grid h-6 place-items-center' }, picture), label);

const GALLERIES = {
  'smartArtDesign.layouts.layouts': both((ctx) => {
    const now = diagramOf(ctx)?.spec.layout;
    return LAYOUTS.map((l) => ({ id: l.id, label: l.label, active: l.id === now,
      preview: named(layoutPicture(l, 'size-5'), l.label), tile: layoutPicture(l, 'size-6') }));
  }),
  'pictureFormat.pictureStyles.pictureLayout': both(() => LAYOUTS.filter((l) => PICTURE_TILES[l.id])
    .map((l) => ({ id: l.id, label: l.label, preview: named(layoutPicture(l), l.label) }))),
  'smartArtDesign.smartArtStyles.smartArtStyles': both((ctx) => {
    const d = diagramOf(ctx);
    return STYLES.map((s) => ({ ...s, active: !!d && s.id === (d.spec.style ?? 'simpleFill'), preview: StyleDrawing(s.id) }));
  }),
  'smartArtDesign.smartArtStyles.changeColors': both((ctx) => {
    const now = diagramOf(ctx)?.spec.colors;
    return COLORS.map((c) => ({ id: c.id, label: c.label, group: c.group, active: c.id === now, preview: h(Swatches, { slots: c.slots }) }));
  }),
  'smartArtFormat.shapes.changeShape': both(() => SHAPE_CHOICES.map((c) => ({ id: c.prst, label: c.name, group: c.group }))),
};

export const SMART_ART_PARTS = {
  dialogs: { chooseASmartArtGraphic: ChooseDialog },
  panes: { smartArtText: { title: 'Type your text here', side: 'left', width: 18, Component: TextPane } },
  galleries: GALLERIES,
};

registerOverlay('smart-art-shapes', ShapesLayer);

// A plain press on a diagram selects it (Word selects the whole graphic), so the caret can leave it and come back. object.at
// gives kind 'graphic' for charts too, so a press selects a chart the same way.
const OBJ = 3; // an object's character (U+FFFC) in the engine's UTF-8 offsets
clickHooks.add(async (client, pos, e, at) => {
  if (!at || e.ctrlKey || e.shiftKey || e.altKey) return false;
  const o = (await client.query('object.at', { page: at.page, x: at.x, y: at.y }))?.value;
  if (o?.kind !== 'graphic') return false;
  pickItem(o.pos, null);
  await client.exec('select.range', { anchor: o.pos, focus: { ...o.pos, off: o.pos.off + OBJ } });
  return true;
});
