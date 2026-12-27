// The diagram layouts and colour variants the galleries, the Choose a Diagram dialog and the buttons read. The ids are the
// engine's (ew_doc smart_art.rs); the labels are Word's (probe/dialogs/choose-a-smartart-graphic.json,
// probe/menus/smartart.smartart-design.change-colors.json). `basicVenn` is not in the probe list, but `venn1` is Word's Basic
// Venn. Descriptions are EasyWriter's own. Pure: node tests load it.

import { GALLERY } from '../../../flow/gallery.mjs';

export const CATEGORIES = ['All', 'List', 'Process', 'Cycle', 'Hierarchy', 'Relationship', 'Matrix', 'Pyramid', 'Picture'];

export const LAYOUTS = [
  { id: 'basicList', label: 'Basic Block List', icon: 'LayoutGrid', groups: ['List'], desc: 'Shows items of equal weight as blocks in rows.' },
  { id: 'process', label: 'Basic Process', icon: 'Workflow', groups: ['Process'], desc: 'Shows steps in order, left to right, with arrows between them.' },
  { id: 'cycle', label: 'Basic Cycle', icon: 'RefreshCw', groups: ['Cycle'], desc: 'Shows steps that repeat, around a circle.' },
  { id: 'orgChart', label: 'Organization Chart', icon: 'Network', groups: ['Hierarchy'], desc: 'Shows who reports to whom, with assistants and branches that hang to one side.' },
  { id: 'hierarchy', label: 'Hierarchy', icon: 'ListTree', groups: ['Hierarchy'], desc: 'Shows a tree, each item below the item it belongs to.' },
  { id: 'radial', label: 'Basic Radial', icon: 'Orbit', groups: ['Cycle', 'Relationship'], desc: 'Shows items around a central idea. The first item is the centre.' },
  { id: 'venn', label: 'Basic Venn', icon: 'Blend', groups: ['Relationship'], desc: 'Shows overlapping ideas as overlapping circles.' },
  { id: 'matrix', label: 'Basic Matrix', icon: 'Grid2x2', groups: ['Matrix'], desc: 'Shows parts of a whole as quadrants.' },
  { id: 'pyramid', label: 'Basic Pyramid', icon: 'Triangle', groups: ['Pyramid'], desc: 'Shows parts that build on each other, largest at the bottom.' },
  { id: 'pictureGrid', label: 'Picture Grid', icon: 'Images', groups: ['Picture'], desc: 'Shows pictures in a grid, each with its caption above it.' },
  { id: 'alternatingPictureBlocks', label: 'Alternating Picture Blocks', icon: 'Images', groups: ['Picture'], desc: 'Shows blocks down a column, each beside its picture, the pictures alternating left and right.' },
  { id: 'snapshotPictureList', label: 'Snapshot Picture List', icon: 'Images', groups: ['Picture'], desc: 'Shows pictures as snapshots in columns, each with its caption below and its sub-items beside it.' },
  { id: 'captionedPictures', label: 'Captioned Pictures', icon: 'Images', groups: ['Picture'], desc: 'Shows pictures in rows, each with its caption below it.' },
  { id: 'bendingPictureCaption', label: 'Bending Picture Caption', icon: 'Images', groups: ['Picture'], desc: 'Shows large pictures in a grid, each with its caption across its lower corner.' },
];

/** Whether each item of layout `id` is a shape of its own, so its children are shapes and not bullets. */
export const isTree = (id) => id === 'hierarchy' || id === 'orgChart';

/** Each picture layout's drawing for four items in a 40 by 24 box: its picture boxes and its text boxes, [x, y, width, height]. */
export const PICTURE_TILES = {
  pictureGrid: {
    pictures: [[10.4, 2.4, 9, 9], [20.6, 2.4, 9, 9], [10.4, 15, 9, 9], [20.6, 15, 9, 9]],
    texts: [[10.4, 0.2, 9, 2], [20.6, 0.2, 9, 2], [10.4, 12.8, 9, 2], [20.6, 12.8, 9, 2]],
  },
  alternatingPictureBlocks: {
    pictures: [[11.4, 0, 5.1, 5.3], [23.4, 6.2, 5.1, 5.3], [11.4, 12.4, 5.1, 5.3], [23.4, 18.7, 5.1, 5.3]],
    texts: [[17.1, 0, 11.5, 5.3], [11.4, 6.2, 11.5, 5.3], [17.1, 12.4, 11.5, 5.3], [11.4, 18.7, 11.5, 5.3]],
  },
  snapshotPictureList: {
    pictures: [[0.1, 1.6, 11.6, 8.3], [0.1, 12.6, 11.6, 8.3], [20.5, 1.6, 11.6, 8.3], [20.5, 12.6, 11.6, 8.3]],
    texts: [[1, 9.9, 11.1, 1], [1, 20.9, 11.1, 1], [21.4, 9.9, 11.1, 1], [21.4, 20.9, 11.1, 1]],
  },
  captionedPictures: {
    pictures: [[4.9, 0.9, 8.2, 7.2], [15.9, 0.9, 8.2, 7.2], [26.9, 0.9, 8.2, 7.2], [15.9, 12.9, 8.2, 7.2]],
    texts: [[4.9, 8.1, 8.2, 3], [15.9, 8.1, 8.2, 3], [26.9, 8.1, 8.2, 3], [15.9, 20.1, 8.2, 3]],
  },
  bendingPictureCaption: {
    pictures: [[5, 0.2, 13.2, 10.1], [20.9, 0.2, 13.2, 10.1], [5, 12.7, 13.2, 10.1], [20.9, 12.7, 13.2, 10.1]],
    texts: [[7.7, 8.5, 11.4, 2.8], [23.6, 8.5, 11.4, 2.8], [7.7, 21, 11.4, 2.8], [23.6, 21, 11.4, 2.8]],
  },
};

/** Diagram Styles: the engine's ids and Word's names. */
export const STYLES = [
  { id: 'simpleFill', label: 'Simple Fill' },
  { id: 'whiteOutline', label: 'White Outline' },
  { id: 'subtleEffect', label: 'Subtle Effect' },
  { id: 'moderateEffect', label: 'Moderate Effect' },
  { id: 'intenseEffect', label: 'Intense Effect' },
];

export const SHAPE_PRESETS = new Set(['rect', 'roundRect', 'ellipse', 'triangle', 'rtTriangle', 'diamond', 'parallelogram', 'trapezoid', 'pentagon', 'hexagon',
  'homePlate', 'chevron', 'rightArrow', 'leftArrow', 'upArrow', 'downArrow', 'leftRightArrow', 'upDownArrow', 'heart', 'star4', 'star5', 'star6', 'pie', 'blockArc']);

/** Word's name of each preset a diagram draws, under its Change Shape group: [{prst, name, group}]. */
export const SHAPE_CHOICES = GALLERY.flatMap((s) => s.shapes.filter(([prst]) => SHAPE_PRESETS.has(prst)).map(([prst, name]) => ({ prst, name, group: s.title })));

export const COLORS = [
  { id: 'colorful', label: 'Colorful - Accent Colors', group: 'Colorful', slots: ['accent1', 'accent2', 'accent3'] },
  ...[1, 2, 3, 4, 5, 6].map((n) => ({ id: `accent${n}`, label: `Colored Fill - Accent ${n}`, group: `Accent ${n}`, slots: [`accent${n}`] })),
];
