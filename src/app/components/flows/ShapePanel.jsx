import { useEffect, useRef, useState } from 'react';
import { PanelBottomClose, PanelBottomOpen, PanelLeftClose, PanelLeftOpen } from 'lucide-react';
import { keyIs } from '../../keybinds.js';
import { lineOf, toolLine } from '../../../tooling/shape-picker.mjs';
import { armTile, BoardShapeList, CHROME, useSnapshot } from '../board/controls.jsx';
import { IconButton } from '../Tip.jsx';

// The library editor's shape panel (SPEC §6g; draw.io-like): the shape picker (BoardShapeList) docked on the left of the board, or
// under it in a narrow editor (FlowEditor). Its width, its height there, collapsed state and closed sections are the user's, kept in
// localStorage.
const KEY = 'daf-writer.shapePanel';
const [MIN, MAX] = [200, 360]; // px, docked left
const [MIN_H, MAX_H] = [120, 480]; // px, docked at the bottom
const root = () => document.getElementById('workspace-root');

function load() {
  try {
    const v = JSON.parse(localStorage.getItem(KEY));
    return { w: Math.min(MAX, Math.max(MIN, Number(v.w) || 240)), h: Math.min(MAX_H, Math.max(MIN_H, Number(v.h) || 220)), collapsed: !!v.collapsed,
      closed: Array.isArray(v.closed) ? v.closed : [] };
  } catch {
    return { w: 240, h: 220, collapsed: false, closed: [] };
  }
}

/** The shape panel of `board` (the library editor's; laid out before it exists, so the editor's opening view is final): search ( / ), collapsible sections; a tile's click arms the tool, a drag
 * places it where it is released on the board, a double-click adds it at the centre of the view (BoardShapeList). Escape in it
 * hands the focus back to the board. Docked left (`dock`) its right edge drags its width (200–360 px); docked at the bottom its top
 * edge drags its height (120–480 px). */
export function ShapePanel({ board, dock = 'left' }) {
  const bottom = dock === 'bottom';
  const [ui, setUi] = useState(load);
  const [last, setLast] = useState(null); // the pen line or text tile last armed (the snapshot does not tell them apart)
  const ref = useRef(null);
  const snap = useSnapshot(board);
  const update = (patch) => setUi((u) => ({ ...u, ...patch }));
  useEffect(() => {
    try {
      localStorage.setItem(KEY, JSON.stringify(ui));
    } catch { /* not kept */ }
  }, [ui]);

  // `/` (not typing) opens it and focuses the search; Escape inside it goes back to the board (before the workspace's Escape).
  useEffect(() => {
    const onKey = (e) => {
      const typing = e.target instanceof HTMLInputElement || e.target.isContentEditable;
      if (!keyIs('flows.find', e) || e.defaultPrevented || typing) return; // §7k
      e.preventDefault();
      update({ collapsed: false });
      requestAnimationFrame(() => ref.current?.querySelector('[aria-label="Search shapes"]')?.focus());
    };
    const onEscape = (e) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      e.preventDefault();
      board?.focus();
    };
    const el = ref.current;
    root()?.addEventListener('keydown', onKey);
    el?.addEventListener('keydown', onEscape);
    return () => {
      root()?.removeEventListener('keydown', onKey);
      el?.removeEventListener('keydown', onEscape);
    };
  }, [board, ui.collapsed]);

  const resize = (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const [x0, y0, w0, h0] = [e.clientX, e.clientY, ui.w, ui.h];
    const handle = e.currentTarget;
    handle.setPointerCapture(e.pointerId);
    const move = (ev) => update(bottom ? { h: Math.min(MAX_H, Math.max(MIN_H, Math.round(h0 - (ev.clientY - y0)))) }
      : { w: Math.min(MAX, Math.max(MIN, Math.round(w0 + ev.clientX - x0))) });
    const up = () => {
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', up);
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', up);
  };

  const toggle = (
    <IconButton label={ui.collapsed ? 'Show shapes' : 'Hide shapes'} keybind={ui.collapsed ? 'flows.find' : undefined} tip={{ side: bottom ? 'top' : 'right' }}
      onMouseDown={(e) => e.preventDefault()} onClick={() => update({ collapsed: !ui.collapsed })}>
      {bottom ? (ui.collapsed ? <PanelBottomOpen /> : <PanelBottomClose />) : ui.collapsed ? <PanelLeftOpen /> : <PanelLeftClose />}
    </IconButton>
  );
  if (ui.collapsed && bottom) {
    return (
      <aside ref={ref} {...CHROME} aria-label="Shapes" className="flex h-8 shrink-0 items-center border-t bg-card px-1.5 text-sm font-semibold">
        <span className="flex-1">Shapes</span>{toggle}
      </aside>
    );
  }
  if (ui.collapsed) {
    return <aside ref={ref} {...CHROME} aria-label="Shapes" className="flex w-8 shrink-0 flex-col items-center border-r bg-card pt-1">{toggle}</aside>;
  }
  const s = snap ?? {};
  // The pressed tile: the shape tool's kind or prefab, the Lines entry the connector tool or the board tool draws, else the text tile armed.
  const line = s.mode === 'connector' ? lineOf(s.conn) : toolLine(s.mode);
  const current = s.mode === 'shape' ? (s.prefab ? `prefab:${s.prefab}` : `kind:${s.shape?.shape}`) : line ? `line:${line}`
    : s.mode === 'text' && last?.startsWith('text:') ? last : null;
  const pick = (r, x) => {
    if (!x || !board) return;
    armTile(board, x);
    setLast(r);
    board.focus(); // the next click on the board places it
  };
  return (
    <aside ref={ref} {...CHROME} aria-label="Shapes" style={bottom ? { height: ui.h } : { width: ui.w }}
      className={`relative flex shrink-0 flex-col bg-card text-sm ${bottom ? 'border-t' : 'border-r'}`}>
      <div className="flex h-8 shrink-0 items-center px-1.5 text-sm font-semibold">
        <span className="flex-1">Shapes</span>
        {toggle}
      </div>
      {board && (
        <BoardShapeList board={board} current={current} tools panel closed={ui.closed} pick={pick}
          toggle={(id) => update({ closed: ui.closed.includes(id) ? ui.closed.filter((c) => c !== id) : [...ui.closed, id] })} />
      )}
      <div role="separator" aria-orientation={bottom ? 'horizontal' : 'vertical'} aria-label="Resize the shapes panel" onPointerDown={resize}
        className={`absolute z-10 hover:bg-ring/40 ${bottom ? 'inset-x-0 -top-1 h-2 cursor-row-resize' : 'inset-y-0 -right-1 w-2 cursor-col-resize'}`} />
    </aside>
  );
}
