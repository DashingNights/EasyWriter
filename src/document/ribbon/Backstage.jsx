// Super-matched File modal (ported from Superamazing ui-word/src/parts/file/modal.rs): centered 860x480 panel inside the
// editor area, 224 px sidebar (Info, Save a Copy, Print, Export, disabled Share, Settings, and Editor Preferences at foot), Tab focus
// trap, and close X / Escape returning focus to the document. A page component with a `Header` draws its own heading (Info).
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { cn } from 'cn';
import { Copy, FileText, FolderOpen, FilePlus, Home, Printer, Settings, Settings2, Share2, Upload, X } from 'lucide-react';
import { Dialog as D } from 'radix-ui';
import { refocusEditor } from '../../app/actions.js';
import { CHROME } from '../../app/components/board/controls.jsx';
import { getState, useStore } from '../../app/store.js';
import { REASONS } from '../../tooling/reasons.mjs';
import { backstagePage, commandOf, run } from '../../tooling/registry.js';
import { setWord } from '../../tooling/ribbon/contexts.js';

/** Opens the File modal on page `id` ('file.info'); no id opens Info; null closes it and gives the editor the focus. `encrypt`: Save
 * a Copy opens with Encrypt with password ticked. */
export function openBackstage(id, { encrypt = false } = {}) {
  const open = getState().word?.backstage;
  setWord({ backstage: id === null ? null : id ?? 'first', encrypt, peek: false });
  if (id === null && open) requestAnimationFrame(() => refocusEditor());
}

const MODAL_W = 860;
const MODAL_H = 480;
const GAP = 16;

const SIDEBAR_ROWS = [
  { id: 'file.info', label: 'Info', icon: FileText, keytip: 'I' },
  { id: 'file.saveAs', label: 'Save a Copy', icon: Copy, keytip: 'A' },
  { id: 'file.print', label: 'Print', icon: Printer, keytip: 'P' },
  { id: 'file.export', label: 'Export', icon: Upload, keytip: 'E' },
  { id: 'file.share', label: 'Share', icon: Share2, keytip: 'Z', off: REASONS.cloud },
  { id: 'file.settings', label: 'Settings', icon: Settings2, keytip: 'G' },
  { id: 'file.options', label: 'Editor Preferences', icon: Settings, keytip: 'T', foot: true, cmd: true },
];

const EXTRA_PAGES = {
  'file.home': { id: 'file.home', label: 'Home', icon: Home, keytip: 'H' },
  'file.new': { id: 'file.new', label: 'New', icon: FilePlus, keytip: 'N' },
  'file.open': { id: 'file.open', label: 'Open', icon: FolderOpen, keytip: 'O' },
};

const ROW_CLS = 'flex h-[27px] w-full shrink-0 items-center gap-2 rounded-md px-2 text-left text-sm whitespace-nowrap outline-none '
  + 'hover:bg-accent/60 focus-visible:bg-accent/60 aria-[current=page]:bg-accent aria-[current=page]:font-semibold '
  + 'aria-disabled:opacity-50 aria-disabled:hover:bg-transparent text-foreground';

/** While `on`: the editor area and the centered 860x480 modal box clamped inside it with 16 px margin. */
function useModalBoxes(on) {
  const [boxes, setBoxes] = useState(null);
  useLayoutEffect(() => {
    if (!on) return undefined;
    const main = document.querySelector('main');
    const measure = () => {
      if (!main) return;
      const a = main.getBoundingClientRect();
      const top = Math.max(a.top, document.querySelector('[data-titlebar]')?.getBoundingClientRect().bottom ?? a.top);
      const height = Math.max(0, a.bottom - top);
      const width = Math.min(MODAL_W, Math.max(280, a.width - 2 * GAP));
      const modalH = Math.min(MODAL_H, Math.max(240, height - 2 * GAP));
      setBoxes({
        area: { left: a.left, top, width: a.width, height },
        modal: {
          left: a.left + Math.max(GAP, (a.width - width) / 2),
          top: top + Math.max(GAP, (height - modalH) / 2),
          width,
          height: modalH,
        },
      });
    };
    measure();
    const ro = new ResizeObserver(measure);
    if (main) ro.observe(main);
    window.addEventListener('resize', measure);
    return () => {
      ro.disconnect();
      window.removeEventListener('resize', measure);
    };
  }, [on]);
  return on ? boxes : null;
}

/** The File modal. Mounted by App.jsx while a Document is open; renders nothing when closed. */
export function Backstage({ spec }) {
  const want = useStore((s) => s.word?.backstage ?? null);
  const title = useStore((s) => (s.draft?.title || '').trim() || 'Untitled');
  const nav = useRef(null);
  const panelRef = useRef(null);
  const resolvedId = want === 'first' ? 'file.info' : want;
  const row = SIDEBAR_ROWS.find((r) => r.id === resolvedId) ?? EXTRA_PAGES[resolvedId] ?? SIDEBAR_ROWS[0];
  const Page = row && backstagePage(row.id);
  const boxes = useModalBoxes(!!want);

  useEffect(() => () => getState().word?.backstage && setWord({ backstage: null }), []);
  if (!want || !boxes) return null;

  const back = spec?.BACKSTAGE?.find((e) => e.id === 'file.back');
  const pick = (r) => {
    if (r.off) return;
    if (r.cmd) {
      openBackstage(null);
      if (commandOf(r.id)) run(r.id);
      return;
    }
    openBackstage(r.id);
  };

  const first = (e) => {
    e.preventDefault();
    nav.current?.querySelector('[aria-current="page"], button')?.focus();
  };

  const trapTab = (e) => {
    if (e.key !== 'Tab' || e.defaultPrevented || !panelRef.current) return;
    const p = panelRef.current;
    const ok = (n) => n.getClientRects().length > 0 && !n.closest('[inert], [popover]') && getComputedStyle(n).visibility !== 'hidden';
    const focusables = [...p.querySelectorAll('a[href], button, input, select, textarea, [tabindex]')]
      .filter((n) => !n.disabled && n.tabIndex >= 0 && ok(n));
    if (!focusables.length) {
      e.preventDefault();
      return;
    }
    const a = document.activeElement;
    const head = focusables[0];
    const tail = focusables[focusables.length - 1];
    if (e.shiftKey ? a === head || a === p : a === tail) {
      e.preventDefault();
      (e.shiftKey ? tail : head).focus();
    }
  };

  const heading = row.id === 'file.info' ? title : row.label;
  const Header = Page?.Header;
  const topRows = SIDEBAR_ROWS.filter((r) => !r.foot);
  const footRows = SIDEBAR_ROWS.filter((r) => r.foot);

  return (
    <D.Root open modal onOpenChange={(open) => !open && openBackstage(null)}>
      <D.Portal>
        <D.Overlay data-backstage-backdrop="" style={boxes.area} className="fixed z-50 bg-black/50" />
        <D.Content ref={panelRef} id="file-modal" {...CHROME} data-backstage={row.id} data-backstage-page={row.id}
          aria-describedby={undefined} style={boxes.modal} tabIndex={-1} onOpenAutoFocus={first}
          onCloseAutoFocus={(e) => e.preventDefault()} onInteractOutside={(e) => e.preventDefault()} onKeyDown={trapTab}
          onEscapeKeyDown={(e) => e.target.closest?.('[data-own-escape]') && e.preventDefault()}
          className="fixed z-50 flex overflow-hidden rounded-island border bg-card text-foreground shadow-2xl outline-none">
          <D.Title className="sr-only">File</D.Title>
          <nav ref={nav} aria-label="File" className="flex w-56 shrink-0 flex-col gap-0.5 border-r bg-muted/40 p-2 text-sm">
            {topRows.map((r) => {
              const Icon = r.icon;
              return (
                <button key={r.id} type="button" data-feature={r.id} data-page={r.cmd ? '' : r.id} data-keytip={r.keytip}
                  aria-current={r.id === row.id ? 'page' : undefined} aria-disabled={r.off ? 'true' : undefined}
                  data-reason={r.off} title={r.off} onClick={() => pick(r)} className={ROW_CLS}>
                  <Icon className="size-4 shrink-0" />
                  <span>{r.label}</span>
                </button>
              );
            })}
            <div className="mt-auto flex flex-col gap-0.5">
              {footRows.map((r) => {
                const Icon = r.icon;
                return (
                  <button key={r.id} type="button" data-feature={r.id} data-page="" data-keytip={r.keytip}
                    onClick={() => pick(r)} className={ROW_CLS}>
                    <Icon className="size-4 shrink-0" />
                    <span>{r.label}</span>
                  </button>
                );
              })}
            </div>
          </nav>
          <section aria-label={heading} className="relative flex min-w-0 flex-1 flex-col px-6 py-3">
            <div className="mb-4 shrink-0 pt-0.5 pr-8">
              {Header ? <Header /> : <h2 className="truncate text-base leading-6 font-semibold">{heading}</h2>}
            </div>
            <button type="button" data-feature={back?.id ?? 'file.back'} data-keytip={back?.keytip} aria-label="Close"
              onClick={() => openBackstage(null)}
              className="absolute top-3.5 right-3.5 inline-flex size-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent/60 hover:text-foreground">
              <X className="size-4" />
            </button>
            <div data-backstage-body="" className="-m-1 min-h-0 flex-1 overflow-auto p-1">
              {Page ? <Page close={() => openBackstage(null)} go={openBackstage} />
                : <p className="text-sm text-muted-foreground">{REASONS[row.needs] ?? REASONS.pending}</p>}
            </div>
          </section>
        </D.Content>
      </D.Portal>
    </D.Root>
  );
}
