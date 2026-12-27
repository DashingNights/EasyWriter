// engine-core (docs/plans/word/briefs/engine-core.md): the document engine's WebAssembly (src/engine/wasm, built from
// engine/crates/wasm) runs in Node: it opens and lays out the Word fixture, runs a command and undoes it, composes, and
// paints, hit-tests and places the caret on a page.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { convert, engineForm, initSync, Engine } from '../src/engine/wasm/ew.js';
import { addBundledFonts } from '../src/engine/fonts/bundled.mjs';

initSync({ module: fs.readFileSync(new URL('../src/engine/wasm/ew_bg.wasm', import.meta.url)) });
// The engine's own fonts ship beside the .wasm, not in it (viewport-design.md section 11): added once for this file's engines.
await addBundledFonts(new Engine(), (url) => fs.readFileSync(url));
const FIXTURE = new URL('../.smoke-data/word/fixture/all-features.docx', import.meta.url);
const START = { story: 'body', path: [0], off: 0 };
const J = JSON.parse;

test('opens the Word fixture, lays it out, runs a command and undoes it', { skip: !fs.existsSync(FIXTURE) && 'no Word fixture here' }, () => {
  const e = new Engine();
  const t0 = performance.now();
  const { pages } = J(e.open(fs.readFileSync(FIXTURE), 'docx'));
  const ms = performance.now() - t0;
  console.log(`fixture: ${pages} pages, read and laid out in ${Math.round(ms)} ms`);
  // 966 in Word; 932 to 966 in WordCraft, by the fonts it has (wordcraft-eval.md section 3).
  assert.ok(pages > 850 && pages < 1100, `${pages} pages`);
  const layout = J(e.takeLayout());
  assert.equal(layout.from, 0);
  assert.equal(layout.pages.length, pages);

  const at = JSON.stringify(J(e.selection()).anchor);
  assert.equal(e.text(at, at), '');
  const r = J(e.exec('text.insert', JSON.stringify({ text: 'Engine check ', raw: true })));
  assert.ok(r.ok && r.changed, JSON.stringify(r));
  const head = J(e.selection()).head;
  assert.equal(e.text(JSON.stringify(START), JSON.stringify(head)), 'Engine check ');
  assert.equal(J(e.takeLayout()).from, 0, 'the edit relays the first page');
  const u = J(e.undo());
  assert.ok(u.ok && u.changed, JSON.stringify(u));
  assert.ok(!e.text(JSON.stringify(START), JSON.stringify(head)).startsWith('Engine check'), 'undo took the text away');
  e.free();
});

test('composes, paints, hit-tests and places the caret on a blank page', () => {
  const e = new Engine();
  // An input method's composition stands in the text and is replaced as it changes.
  J(e.compose('ni', 2, 2));
  const c = J(e.compose('你好', 2, 2));
  assert.equal(e.text(JSON.stringify(c.anchor), JSON.stringify(c.head)), '你好');
  e.commit();
  J(e.undo());
  assert.equal(e.text(JSON.stringify(START), JSON.stringify(c.head)), '', 'the composition is one undo step');
  e.insertText('Hello 你好');

  const { pages } = J(e.pages());
  assert.ok(pages[0].w > 500 && pages[0].h > 700, JSON.stringify(pages[0]));
  const r = e.paint(0, 1);
  assert.equal(r.width, Math.round(pages[0].w));
  const px = r.pixels;
  let ink = 0;
  for (let i = 0; i < px.length; i += 4) if (px[i] < 128) ink++;
  r.free();
  assert.ok(ink > 20, `${ink} dark pixels`);

  const caret = J(e.caret(JSON.stringify(J(e.selection()).head)));
  assert.equal(caret.page, 0);
  assert.ok(caret.h > 5 && caret.x > 50, JSON.stringify(caret));
  const hit = J(e.hit(0, caret.x - 1, caret.y + caret.h / 2)).pos;
  assert.ok(hit && hit.off > 0, JSON.stringify(hit));
  const next = J(e.move(JSON.stringify(START), 'word', 1));
  assert.ok(next.pos.off > 0, JSON.stringify(next));
  assert.equal(J(e.state('["format.bold"]'))['format.bold'].enabled, true);
  e.free();
});

test('a cancelled composition leaves the selection it replaced and the Redo step, and a command that changes nothing leaves it open', () => {
  const e = new Engine();
  const all = () => e.text(JSON.stringify(START), JSON.stringify(J(e.exec('caret.docEnd', '{}')) && J(e.selection()).head));
  e.insertText('one two');
  assert.ok(J(e.exec('select.all', '{}')).ok);
  assert.ok(J(e.exec('format.bold', '{}')).changed);
  assert.ok(J(e.undo()).changed);
  const was = J(e.selection());
  assert.notDeepEqual(was.anchor, was.head);
  e.compose('n', 1, 1);
  e.compose('ni', 2, 2);
  // Asking for a state changes nothing, so the next text still replaces the composition.
  assert.equal(J(e.exec('tools.wordCount', '{}')).changed, false);
  const c = J(e.compose('你', 1, 1));
  assert.equal(e.text(JSON.stringify(c.anchor), JSON.stringify(c.head)), '你');
  e.compose('', 0, 0);
  assert.deepEqual(J(e.selection()), was, 'the replaced text is selected again');
  assert.ok(J(e.redo()).changed, 'the undone step is still there to redo');
  assert.equal(all(), 'one two');
  // With none open, an empty text takes nothing away.
  J(e.exec('select.all', '{}'));
  e.compose('', 0, 0);
  assert.equal(all(), 'one two');
  e.free();
});

test('a new document and a text file read in are on Letter paper in inches with dates month first, and the overlay shades the fields', () => {
  const e = new Engine();
  const letter = () => { const { pages: [p] } = J(e.pages()); return [p.w, p.h]; };
  assert.deepEqual(letter(), [612, 792]);
  assert.ok(J(e.exec('insert.dateTime', '{}')).ok);
  const date = e.text(JSON.stringify(START), JSON.stringify(J(e.selection()).head));
  // The engine's clock is UTC's or this machine's: the day may be either.
  const now = new Date();
  assert.ok([now.toLocaleDateString('en-US'), now.toLocaleDateString('en-US', { timeZone: 'UTC' })].includes(date), date);
  const { units, fieldShading } = J(e.exec('file.options', JSON.stringify({ typingReplacesSelection: true }))).value;
  assert.deepEqual([units, fieldShading], ['inches', 'never']);
  e.open(new TextEncoder().encode('Hello'), 'txt');
  assert.deepEqual(letter(), [612, 792]);
  e.free();
});

test('a change that moves no line still sends a layout event, and commit leaves the caret at the composition end', () => {
  const e = new Engine();
  e.insertText('Hello');
  const { version } = J(e.takeLayout());
  assert.ok(J(e.exec('design.pageColor', JSON.stringify({ color: '123ABC' }))).changed);
  const ev = J(e.takeLayout() ?? 'null');
  assert.ok(ev && ev.version > version, 'the page colour sends a layout event');
  assert.equal(e.takeLayout(), undefined, 'and only one');

  // The input method's own selection sits at the composition's start; commit moves the caret to its end.
  const c = J(e.compose('你好', 0, 0));
  e.commit();
  const sel = J(e.selection());
  assert.deepEqual([sel.anchor, sel.head], [c.head, c.head]);
  e.free();
});

test('a date field with no format of its own shows month first however its document is opened', () => {
  const e = new Engine();
  assert.ok(J(e.exec('insert.field', JSON.stringify({ instr: 'DATE' }))).ok);
  const model = e.save('engine');
  const docx = e.save('docx');
  const shown = (d) => new TextDecoder().decode(d.save('txt')).trim();
  // The engine's clock is UTC's or this machine's: the day may be either.
  const now = new Date();
  const today = [now.toLocaleDateString('en-US'), now.toLocaleDateString('en-US', { timeZone: 'UTC' })];
  const opens = {
    'a stored draft': (d) => d.open(model, 'engine'),
    'a stored draft in steps': (d) => { d.openBegin(model); while (!d.openStep(5)); d.openEnd(); },
    'a .docx': (d) => d.open(docx, 'docx'),
    'a .docx through the helper': (d) => d.open(engineForm(docx, 'docx'), 'engine'),
    'a stored draft converted': (d) => d.open(convert(model, 'docx'), 'docx'),
    'a restored version': (d) => assert.ok(J(d.exec('file.restoreVersion', JSON.stringify({ data: Buffer.from(model).toString('base64'), kind: 'engine' }))).ok),
  };
  const wrong = Object.entries(opens).map(([how, open]) => { const d = new Engine(); open(d); const t = shown(d); d.free(); return [how, t]; }).filter(([, t]) => !today.includes(t));
  assert.deepEqual(wrong, []);
  e.free();
});
