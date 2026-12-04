import fs from 'node:fs';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keyAmong } from '../src/app/keybinds.js';
import { chordOf, DEFS, isMac, setMac } from '../src/app/keys.mjs';
import { createKeymap } from '../src/engine/input/keys.mjs';
import { APP, CORE } from '../src/document/canvas/commands.mjs';
import { Place } from '../src/tooling/ribbon/place.mjs';
import { checkPassword, DO_NOT_MATCH, ENTER_A_PASSWORD } from '../src/document/wp/backstage/passwordCheck.mjs';
import { styleItems } from '../src/document/wp/find/styleItems.mjs';

test('Place positions islands and popups for topCentre, topLeft, and bottom layouts', () => {
  const topCentre = new Place('topCentre');
  assert.equal(topCentre.popupSide(), 'bottom');
  assert.equal(topCentre.startsLeft(), false);
  assert.equal(topCentre.stack(true), null);
  assert.equal(topCentre.leftPart().includes('flex-1 justify-end'), true);

  const topLeft = new Place('topLeft');
  assert.equal(topLeft.popupSide(), 'bottom');
  assert.equal(topLeft.startsLeft(), true);
  assert.equal(topLeft.stack(true), null);
  assert.equal(topLeft.leftPart().includes('flex-1'), false);

  const bottom = new Place('bottom');
  assert.equal(bottom.popupSide(), 'top');
  assert.equal(bottom.bottom(), true);
  assert.equal(bottom.stack(true)?.style?.bottom.includes('110.5px'), true);
  assert.equal(bottom.stack(false)?.style?.bottom.includes('9.75px'), true);
  assert.equal(Place.probeStyle().top.includes('--ribbon-row'), true);
  assert.equal(Place.probeStyle().bottom.includes('--editor'), true);
});

test('Place.islandRoom tracks band width changes symmetrically and clamps at zero', () => {
  assert.equal(Place.islandRoom(1200), 1150);
  assert.equal(Place.islandRoom(800), 750);
  assert.equal(Place.islandRoom(1200), 1150);
  assert.equal(Place.islandRoom(40), 0);
  assert.equal(Place.islandRoom(0), 0);
});

test('checkPassword rejects empty and mismatched passwords and accepts matching ones', () => {
  assert.deepEqual(checkPassword('', ''), { field: 'password', message: ENTER_A_PASSWORD });
  assert.deepEqual(checkPassword('secret1', 'secret2'), { field: 'confirm', message: DO_NOT_MATCH });
  assert.equal(checkPassword('secret1', 'secret1'), null);
});

test('styleItems keeps paragraph, character, and linked styles sorted case-insensitively', () => {
  const sheet = {
    styles: [
      { id: 'TableNormal', name: 'Normal Table', type: 'table' },
      { id: 'Subtitle', name: 'subtitle', type: 'linked' },
      { id: 'Emphasis', name: 'Emphasis', type: 'character' },
      { id: 'Normal', name: 'Normal', type: 'paragraph' },
      { id: 'ListNormal', name: 'No List', kind: 'numbering' },
    ],
  };
  assert.deepEqual(styleItems(sheet), [
    { value: 'Emphasis', label: 'Emphasis' },
    { value: 'Normal', label: 'Normal' },
    { value: 'Subtitle', label: 'subtitle' },
  ]);
});

test('CORE maps all three Super ribbon layout switchers as APP commands', () => {
  assert.equal(CORE['frame.tabRow.ribbonDisplayOptions.layoutTopCentre'], APP);
  assert.equal(CORE['frame.tabRow.ribbonDisplayOptions.layoutTopLeft'], APP);
  assert.equal(CORE['frame.tabRow.ribbonDisplayOptions.layoutBottom'], APP);
});

test('createKeymap leaves Ctrl+Space and Ctrl+Tab to app shortcuts while routing Ctrl+Shift+Z to font.resetChar', () => {
  setMac(false);
  const calls = [];
  const keymap = createKeymap({
    defs: DEFS,
    among: keyAmong,
    chordOf,
    isMac,
    tool: (cmd) => () => calls.push(cmd),
  });
  assert.equal(keymap({ code: 'Space', ctrlKey: true, metaKey: false, altKey: false, shiftKey: false }), null);
  assert.equal(keymap({ code: 'Tab', ctrlKey: true, metaKey: false, altKey: false, shiftKey: false }), null);
  const reset = keymap({ code: 'KeyZ', ctrlKey: true, metaKey: false, altKey: false, shiftKey: true });
  assert.equal(typeof reset?.run, 'function');
  reset.run();
  assert.deepEqual(calls, ['font.resetChar']);
});

test('inline box canvas editing wires setAttrs, sticky active board, canvas session, and viewport bounds', () => {
  const boxes = fs.readFileSync(new URL('../src/document/canvas/boxes.jsx', import.meta.url), 'utf8');
  const wb = fs.readFileSync(new URL('../src/whiteboard.js', import.meta.url), 'utf8');
  const canvas = fs.readFileSync(new URL('../src/canvas.js', import.meta.url), 'utf8');
  const app = fs.readFileSync(new URL('../src/app/App.jsx', import.meta.url), 'utf8');
  const bar = fs.readFileSync(new URL('../src/app/components/board/CanvasBar.jsx', import.meta.url), 'utf8');
  const ribbon = fs.readFileSync(new URL('../src/app/components/board/ItemRibbon.jsx', import.meta.url), 'utf8');

  // editBox commits back into Board via setAttrs and registers with setCanvasSession
  assert.match(boxes, /cur = next;\s*board\.setAttrs\(next\);/);
  assert.match(boxes, /setCanvasSession\(boxSession\)/);
  assert.match(boxes, /if \(canvasEditor\.get\(\) === boxSession\) setCanvasSession\(null\)/);
  assert.match(boxes, /sticky: true/);

  // Board keeps activeBoard sticky and prevents mousedown focus steal outside active text edits
  assert.match(wb, /list\.find\(\(b\) => b\.host\?\.sticky\) \?\? null/);
  assert.match(wb, /onMouseDown = \(e\) => \{\s*if \(this\.editingId && this\.editText\(\)\?\.contains\(e\.target\)\) return;\s*e\.preventDefault\(\);/);
  assert.match(canvas, /export function setCanvasSession\(s\)/);

  // usePageLeft resolves engine surfaces/viewports and offsets rail dock below the top ruler
  assert.match(app, /board\.dom\?\.closest\?\.\('\[data-viewport\]'\)/);
  assert.match(app, /board\.dom\?\.closest\?\.\('\[data-surface\], \.page'\)/);
  assert.match(app, /top: Math\.max\(0, vr\.top - ar\.top\)/);
  assert.match(app, /style=\{\{ top: dock\.top,/);

  // CanvasBar and ItemRibbon respect viewportRect and hide ItemRibbon when itemRect is missing
  assert.match(bar, /return viewportRect\(\);/);
  assert.match(ribbon, /if \(el && !r\) \{\s*el\.style\.visibility = 'hidden';/);
  assert.match(ribbon, /style=\{\{ visibility: 'hidden' \}\}/);
});
