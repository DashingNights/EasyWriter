// The Paste Options button on a canvas draft (docs/plans/engine/stage2/gaps.md clipboard, G29): at the end of the last paste
// while the engine keeps it (edit.pasteOptions), as the DOM editor's button.js draws it there. A click, or the paste.optionsButton
// row (hooks.pasteMenu), opens its menu; a pick runs paste.optionsButton with that choice, so the engine pastes again in one undo
// step. Letters pick while the menu is open; Esc closes it.
import { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { cn } from 'cn';
import { ChevronDown, Clipboard, ClipboardList, ClipboardPaste, ClipboardType, Columns3, Image, ListOrdered, Rows3, Table2 } from 'lucide-react';
import { Tip } from '../../../app/components/Tip.jsx';
import { ctxOf, run, useWordValue } from '../../../tooling/registry.js';
import { REPASTE, hooks } from '../../canvas/rows/home.mjs';
import { LABELS, LETTERS } from './modes.mjs';

const PASTE_ICONS = {
  keepSourceFormatting: ClipboardPaste,
  mergeFormatting: Clipboard,
  keepTextOnly: ClipboardType,
  picture: Image,
  nestTable: Table2,
  insertAsNewRows: Rows3,
  overwriteCells: Columns3,
  continue: ListOrdered,
  new: ClipboardList,
};

const MORE = { nestTable: ['Nest Table', 'N'], insertAsNewRows: ['Insert as New Rows', 'R'], overwriteCells: ['Overwrite Cells', 'O'],
  continue: ['Continue List', 'C'], new: ['New List', 'N'] };
const MENU_ID = Object.fromEntries(Object.entries(REPASTE).map(([dom, eng]) => [eng, dom])); // edit.repaste's option → the menu id

let open = false;
let version = 0;
const fns = new Set();
const setOpen = (v) => {
  open = v;
  version++;
  for (const fn of fns) fn();
  return true;
};
hooks.pasteMenu = () => setOpen(!open);

/** The menu rows of the last paste `lp` → [{id, label, letter}]. */
const rowsOf = (lp) => lp.options.map((o) => {
  const id = MENU_ID[o] ?? o;
  const [label, letter] = MORE[id] ?? [LABELS[id] ?? id, LETTERS[id] ?? id[0].toUpperCase()];
  return { id, label, letter };
});

/** Drawn over each page of the focused canvas draft; shows on the page holding the last paste's end. */
export function CanvasPasteButton({ session, page, k }) {
  // Only the last paste re-renders it (as text, so a new snapshot with the same paste does not): a keystroke's snapshot reaches
  // every visible page's copy.
  const pasted = useWordValue((ctx) => {
    const e = ctx.engine?.id === session ? ctx.stateOf('edit.pasteOptions') : null;
    return e?.checked ? JSON.stringify(e.value) : '';
  });
  useSyncExternalStore((fn) => (fns.add(fn), () => fns.delete(fn)), () => version);
  const lp = useMemo(() => (pasted ? JSON.parse(pasted) : null), [pasted]);
  const [at, setAt] = useState(null);
  const endKey = JSON.stringify(lp?.end ?? null);
  useEffect(() => {
    let live = true;
    if (!lp) {
      setAt(null);
      if (open) setOpen(false);
      return undefined;
    }
    Promise.resolve(ctxOf().engine?.caret(lp.end)).then((c) => live && setAt(c ?? null));
    return () => {
      live = false;
    };
  }, [endKey]); // eslint-disable-line react-hooks/exhaustive-deps
  const rows = lp ? rowsOf(lp) : [];
  useEffect(() => {
    if (!open || !lp || at?.page !== page) return undefined;
    const keys = (ev) => {
      if (ev.ctrlKey || ev.altKey || ev.metaKey) return;
      if (ev.key === 'Escape') {
        ev.preventDefault();
        ev.stopPropagation();
        setOpen(false);
        return;
      }
      const row = ev.key.length === 1 && rows.find((r) => r.letter === ev.key.toUpperCase());
      if (row) {
        ev.preventDefault();
        ev.stopPropagation();
        setOpen(false);
        run('paste.optionsButton', row.id);
      } else setOpen(false);
    };
    document.addEventListener('keydown', keys, true);
    return () => document.removeEventListener('keydown', keys, true);
  });
  if (!lp || !at || at.page !== page) return null;
  return (
    <div data-paste-options="" className="absolute flex flex-col items-start" style={{ left: at.x * k + 2, top: (at.y + at.h) * k + 2, pointerEvents: 'auto' }}>
      <button type="button" aria-label="Paste Options" aria-haspopup="menu" aria-expanded={open} title="Paste Options (Ctrl)"
        className="inline-flex h-6 items-center gap-0.5 rounded-sm border border-border bg-popover px-1 text-popover-foreground shadow-sm outline-none hover:bg-accent focus-visible:border-ring"
        onMouseDown={(ev) => ev.preventDefault()} onClick={() => setOpen(!open)}>
        <ClipboardPaste className="size-4" />
        <ChevronDown className="size-3" />
      </button>
      {open && (
        <div role="menu" aria-label="Paste Options" data-word-paste-menu=""
          className="mt-0.5 flex gap-0.5 rounded-island border bg-popover p-1 text-popover-foreground shadow-lg">
          {rows.map((r) => {
            const Icon = PASTE_ICONS[r.id] ?? ClipboardPaste;
            const active = MENU_ID[lp.option] === r.id || lp.option === r.id;
            return (
              <Tip key={r.id} title={`${r.label} (${r.letter})`} side="bottom">
                <button type="button" role="menuitem" data-item={r.id} data-letter={r.letter} aria-label={r.label}
                  aria-checked={active || undefined}
                  className={cn('inline-flex size-8 items-center justify-center rounded-sm hover:bg-accent focus-visible:bg-accent focus-visible:outline-none',
                    active && 'bg-accent')}
                  onMouseDown={(ev) => ev.preventDefault()} onClick={() => (setOpen(false), run('paste.optionsButton', r.id))}>
                  <Icon className="size-4" />
                </button>
              </Tip>
            );
          })}
        </div>
      )}
    </div>
  );
}
