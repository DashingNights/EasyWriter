// Floating-island ribbon (ported from Superamazing ui-word/src/ribbon/view.rs & place.rs): File cog island, QAT island,
// icon-only main and contextual tab islands, row controls island, and a floating 97.5 px tool island without group footer labels.
// TopCentre and TopLeft sit above the page area; Bottom floats the row stack and tool island over --editor with CoverProbe.
import { Fragment, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { cn } from 'cn';
import {
  BookOpen, ChartColumn, ChevronDown, ChevronUp, CircleHelp, Code, Cuboid, Eye, FileCog, Glasses, House, Image,
  LayoutTemplate, ListTree, Mail, Network, PaintBucket, Paintbrush, PanelTop, PenLine, PenTool, PencilRuler, Pin,
  Radical, Shapes, SpellCheck, SquareDashedText, SquarePlus, Table, TableCellsSplit,
} from 'lucide-react';
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuSeparator, DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { CHROME, keepFocus as keepBoardFocus } from '../../app/components/board/controls.jsx';
import { Tip } from '../../app/components/Tip.jsx';
import { keepFocus } from '../../app/components/Toolbar.jsx';
import { afterSlide } from '../../app/sliding.js';
import { getState, useStore } from '../../app/store.js';
import { insetChanged, useViewportInset } from '../../app/viewport.js';
import { wordSettings } from '../../document/word/settings.mjs';
import { ReadAloudIsland } from '../../document/wp/proofing/ReadAloudIsland.jsx';

const TAB_ICONS = {
  home: House, insert: SquarePlus, draw: PenLine, design: PencilRuler, layout: LayoutTemplate, references: BookOpen,
  mailings: Mail, review: SpellCheck, view: Eye, developer: Code, help: CircleHelp, tableDesign: Table,
  tableLayout: TableCellsSplit, pictureFormat: Image, graphicsFormat: PenTool, shapeFormat: Shapes,
  textBox: SquareDashedText, smartArtDesign: Network, smartArtFormat: Paintbrush, chartDesign: ChartColumn,
  chartFormat: PaintBucket, model3d: Cuboid, headerFooter: PanelTop, equation: Radical, outlining: ListTree,
  immersiveReader: Glasses,
};
import { run, useWordCtx } from '../registry.js';
import { pickTab, setWord, useRibbonTabs } from './contexts.js';
import { EXTRA } from './extra.mjs';
import { fit, galleryOfGroup, groupAt, itemOf, itemsOf, layoutTab, LEVELS, loneGroup } from './layout.mjs';
import { shareSpec } from './menus.jsx';
import { BTN, Control, GroupGuard, iconOf, Launcher, RibbonContext, stateOf, useOutside } from './parts.jsx';
import { HIT, ISLAND, Place, SMALL_ISLAND } from './place.mjs';

let current = null;

export function toggleRibbon() {
  run('frame.tabRow.collapse');
}

export function showRibbonTab(id) {
  if (current) pickTab(current, id);
  else setWord({ tab: id });
  if (getState().word?.ribbon === 'tabs') setWord({ peek: true });
}

const controlOf = (spec, id) => itemOf(spec, id) ?? (EXTRA[id] ? itemOf({ CONTROLS: EXTRA }, id) : null);

let adaptive = true;

if (typeof window !== 'undefined') {
  window.__word = Object.assign(window.__word ?? {}, {
    ribbon: {
      show: showRibbonTab,
      toggle: toggleRibbon,
      word: setWord,
      adaptive: (on) => {
        adaptive = !!on;
        setWord({ fitVersion: (getState().word?.fitVersion ?? 0) + 1 });
      },
    },
  });
}

// TAB_ROW ids drawn directly or skipped from the floating row controls island (Share is cloud-only and omitted in Super's island row).
const OWN = /\.(collapse|ribbonDisplayOptions|share)$/;

const TAB_CLS = 'relative grid size-8 shrink-0 place-items-center rounded-md outline-none hover:bg-accent/60 '
  + 'focus-visible:ring-1 focus-visible:ring-ring aria-disabled:opacity-50 aria-disabled:hover:bg-transparent';

/** One group: columns and optional bottom-right launcher; separators divide groups and labels stay aria-only. */
function Group({ g }) {
  if (g.collapsed) return <CollapsedGroup g={g} />;
  return (
    <div role="group" aria-label={g.label} data-group={g.id} data-keytip={g.keytip ?? undefined} data-level={g.level || undefined}
      className="relative flex shrink-0 items-stretch gap-1 border-r border-border/70 px-1 py-2 last:border-r-0">
      <GroupGuard id={g.id} fallback={<div className="flex flex-1" />}>
        <div className="flex min-h-0 flex-1 items-stretch gap-1">
          {g.columns.map((col, i) => <Column key={i} col={col} />)}
        </div>
      </GroupGuard>
      {g.launcher && <Launcher item={g.launcher} />}
    </div>
  );
}

/** A collapsed group: large button opening a full-size group popup on click or KeyTip. */
function CollapsedGroup({ g }) {
  const [open, setOpen] = useState(false);
  const outer = useContext(RibbonContext);
  const Icon = iconOf(outer.icons, itemsOf(g.columns)[0]?.control.icon);
  const inner = useMemo(() => ({ ...outer, done: () => { setOpen(false); outer.done?.(); } }), [outer]);
  return (
    <div role="group" aria-label={g.label} data-group={g.id} data-keytip={g.keytip ?? undefined} data-group-collapsed=""
      className="relative flex shrink-0 items-stretch border-r border-border/70 px-1 py-1 last:border-r-0">
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger asChild>
          <button type="button" data-group-button={g.id} data-keytip={g.keytip ?? undefined} aria-label={g.label} onMouseDown={keepFocus}
            className={cn(BTN, 'h-full min-w-[48px] flex-col justify-start px-1 text-[12px] leading-[14px]')}>
            <span className="flex h-[42px] shrink-0 items-center justify-center pt-1"><Icon className="size-8 shrink-0" strokeWidth={1.25} /></span>
            <span className="flex flex-col items-center whitespace-nowrap">
              <span>{g.label}</span>
              <span className="inline-flex items-center gap-0.5"><ChevronDown className="size-3 opacity-70" /></span>
            </span>
          </button>
        </PopoverTrigger>
        <PopoverContent side={outer.popupSide ?? 'bottom'} align="start" data-group-popup={g.id} className="w-auto p-0"
          onOpenAutoFocus={keepFocus} onCloseAutoFocus={keepFocus}>
          <RibbonContext.Provider value={inner}>
            <div className="flex h-[97.5px] py-0.5"><Group g={{ ...g, collapsed: false, level: 0 }} /></div>
          </RibbonContext.Provider>
        </PopoverContent>
      </Popover>
    </div>
  );
}

function Column({ col }) {
  if (col.kind !== 'rows') return col.item ? <div className="flex items-stretch"><Control item={col.item} /></div> : null;
  const n = col.rows.length + (col.caption ? 1 : 0);
  return (
    <div className={cn('flex flex-col', n >= 3 ? 'justify-start gap-[3px]' : 'justify-center gap-2 pb-1')}>
      {col.caption && <div className="h-[22px] px-1 text-[12px] leading-[22px] whitespace-nowrap">{col.caption}</div>}
      {col.rows.map((row, i) => (
        <div key={i} className="flex h-[22px] items-center gap-1.5">
          {row.map((e) => (e.join
            ? <span key={e.join[0].id} className="inline-flex items-center">{e.join.map((it) => <Control key={it.id} item={it} caption={col.caption} />)}</span>
            : <Control key={e.id} item={e} caption={col.caption} />))}
        </div>
      ))}
    </div>
  );
}

const LAYOUT_CHOICES = [
  ['topLeft', 'Top left', 'frame.tabRow.ribbonDisplayOptions.layoutTopLeft'],
  ['topCentre', 'Top centre', 'frame.tabRow.ribbonDisplayOptions.layoutTopCentre'],
  ['bottom', 'Bottom', 'frame.tabRow.ribbonDisplayOptions.layoutBottom'],
];

const LAYOUT_SHAPES = {
  topLeft: { row: [6.5, 2, 9], tool: [2, 6, 14, 4] },
  topCentre: { row: [7.5, 2, 9], tool: [4, 6, 16, 4] },
  bottom: { row: [7.5, 6.5, 9], tool: [4, 10, 16, 4] },
};

function LayoutPicture({ layout }) {
  const { row, tool } = LAYOUT_SHAPES[layout] ?? LAYOUT_SHAPES.topCentre;
  return (
    <svg data-layout-picture={layout} viewBox="0 0 24 16" className="h-5 w-7 shrink-0 text-muted-foreground" fill="none" aria-hidden="true">
      <rect x="0.5" y="0.5" width="23" height="15" rx="2" stroke="currentColor" />
      <rect x="2" y="2" width="3" height="2.5" rx="0.8" fill="currentColor" opacity="0.9" />
      <rect x={row[0]} y={row[1]} width={row[2]} height="2.5" rx="0.8" fill="currentColor" opacity="0.9" />
      <rect x={tool[0]} y={tool[1]} width={tool[2]} height={tool[3]} rx="1" fill="currentColor" opacity="0.55" />
    </svg>
  );
}

/** Display options corner menu: Show tabs only / Always show Ribbon and Top left / Top centre / Bottom placement. */
function DisplayOptions({ item, corner, layout, collapsed, popupSide }) {
  const { ctx, spec, done } = useContext(RibbonContext);
  const st = stateOf(item, ctx, spec);
  if (!st) return null;
  const Arrow = popupSide === 'top' ? ChevronUp : ChevronDown;
  const displayVal = collapsed ? 'tabs' : 'always';
  return (
    <div className={corner}>
      <Tip title={st.label} side={popupSide}>
        <span data-feature={item.id} className="relative inline-flex">
          <DropdownMenu>
            <DropdownMenuTrigger asChild disabled={st.off}>
              <button type="button" data-keytip={item.control.keytip} data-keytip-level="top" aria-label={st.label} tabIndex={-1}
                aria-disabled={st.off || undefined} onMouseDown={keepFocus}
                className="inline-flex h-3 w-4 items-center justify-center rounded-sm text-muted-foreground outline-none hover:bg-accent/60 focus-visible:ring-1 focus-visible:ring-ring data-[state=open]:bg-accent">
                <Arrow className="size-3" />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent side={popupSide} align="end" onCloseAutoFocus={(e) => e.preventDefault()}>
              <DropdownMenuRadioGroup value={displayVal} onValueChange={(v) => {
                run(v === 'tabs' ? 'frame.tabRow.ribbonDisplayOptions.showTabsOnly' : 'frame.tabRow.ribbonDisplayOptions.alwaysShowRibbon');
                done?.();
              }}>
                <DropdownMenuRadioItem value="tabs">Show tabs only</DropdownMenuRadioItem>
                <DropdownMenuRadioItem value="always">Always show Ribbon</DropdownMenuRadioItem>
              </DropdownMenuRadioGroup>
              <DropdownMenuSeparator />
              <DropdownMenuRadioGroup value={layout} onValueChange={(v) => {
                const choice = LAYOUT_CHOICES.find(([k]) => k === v);
                if (choice) run(choice[2]);
                done?.();
              }}>
                {LAYOUT_CHOICES.map(([k, label]) => (
                  <DropdownMenuRadioItem key={k} value={k}>
                    <LayoutPicture layout={k} />
                    <span>{label}</span>
                  </DropdownMenuRadioItem>
                ))}
              </DropdownMenuRadioGroup>
            </DropdownMenuContent>
          </DropdownMenu>
        </span>
      </Tip>
    </div>
  );
}

/** Measures bottom cover in Bottom layout so the page area and bottom overlays clear the floating islands. */
function CoverProbe() {
  const ref = useRef(null);
  useViewportInset(true);
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === 'undefined') return undefined;
    const sync = () => {
      const h = el.getBoundingClientRect().height;
      if ((getState().word?.ribbonCover ?? 0) !== h) setWord({ ribbonCover: h });
      insetChanged();
    };
    const ro = new ResizeObserver(sync);
    ro.observe(el);
    sync();
    return () => {
      ro.disconnect();
      if (getState().word?.ribbonCover) setWord({ ribbonCover: 0 });
      insetChanged();
    };
  }, []);
  return <div ref={ref} data-cover-probe="" data-viewport-inset="bottom" aria-hidden="true" style={Place.probeStyle()} />;
}

const measured = new Map();
let rem = 0;
const remPx = () => rem || (rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 0) || 16;

function Measure({ model, onDone }) {
  const ref = useRef(null);
  useLayoutEffect(() => {
    const widths = {};
    for (const el of ref.current.querySelectorAll('[data-measure-group]')) {
      const [id, lv] = el.dataset.measureGroup.split('|');
      (widths[id] ??= [])[Number(lv)] = el.getBoundingClientRect().width;
    }
    onDone(widths);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div data-measure="" aria-hidden inert className="pointer-events-none invisible absolute top-0 left-0 size-0 overflow-hidden">
      <div ref={ref} className="flex h-[97.5px] w-max items-stretch">
        {model.groups.flatMap((g) => LEVELS.map((lv) => (
          <div key={`${g.id}|${lv}`} data-measure-group={`${g.id}|${lv}`} className="flex shrink-0 items-stretch"><Group g={groupAt(g, lv)} /></div>
        )))}
      </div>
    </div>
  );
}

function roomOf(rootEl, boxEl, layout) {
  const bandWidth = rootEl?.clientWidth ?? 0;
  if (!bandWidth) return 0;
  let chrome = 10;
  let padRight = 16;
  if (boxEl && typeof getComputedStyle === 'function') {
    const panel = boxEl.parentElement;
    if (panel) {
      const ps = getComputedStyle(panel);
      chrome = (parseFloat(ps.paddingLeft) || 0) + (parseFloat(ps.paddingRight) || 0)
        + (parseFloat(ps.borderLeftWidth) || 0) + (parseFloat(ps.borderRightWidth) || 0);
    }
    const bs = getComputedStyle(boxEl);
    padRight = (parseFloat(bs.paddingLeft) || 0) + (parseFloat(bs.paddingRight) || 0);
  }
  const side = layout === 'bottom' ? 19.5 : 24;
  return Place.islandRoom(bandWidth, { side, chrome, padRight });
}

function useFit(model, root, box, layout) {
  const key = model ? `${model.id}|${remPx()}` : null;
  const [widths, setWidths] = useState(() => (key ? measured.get(key) ?? null : null));
  const [room, setRoom] = useState(0);
  useStore((s) => s.word?.fitVersion);
  useEffect(() => setWidths(key ? measured.get(key) ?? null : null), [key]);
  useEffect(() => {
    if (!root.current || typeof ResizeObserver === 'undefined') return undefined;
    const read = () => {
      if (!afterSlide(read)) setRoom(roomOf(root.current, box.current, layout));
    };
    const ro = new ResizeObserver(read);
    ro.observe(root.current);
    window.addEventListener('resize', read);
    read();
    return () => {
      ro.disconnect();
      window.removeEventListener('resize', read);
    };
  }, [root, box, !!model, layout]); // eslint-disable-line react-hooks/exhaustive-deps
  const result = useMemo(() => {
    if (!model || !widths || !room || !adaptive) return null;
    const col = 5.75 * remPx() + 1;
    return fit(model.groups.map((g) => {
      const gal = galleryOfGroup(g);
      return { id: g.id, widths: widths[g.id] ?? [0, 0, 0, 0], gallery: gal && { cols: gal.cols, min: Math.min(3, gal.cols), col }, lone: loneGroup(g) };
    }), room - 1);
  }, [model, widths, room, adaptive]); // eslint-disable-line react-hooks/exhaustive-deps
  const groups = model ? model.groups.map((g) => groupAt(g, result?.levels[g.id] ?? 0, result?.cols[g.id] ?? null)) : [];
  const measure = model && !widths && adaptive
    ? <Measure key={key} model={model} onDone={(w) => { measured.set(key, w); setWidths(w); }} /> : null;
  return { groups, measure, overflow: !!result?.overflow };
}

export function Ribbon({ spec, icons, boxes, onFile, qat = [], show = [], autoHide = false }) {
  current = spec;
  shareSpec(spec, icons);
  const ctx = useWordCtx();
  const { tabs, tab } = useRibbonTabs(spec, ctx, show);
  const collapsed = useStore((s) => s.word?.ribbon === 'tabs');
  const peek = useStore((s) => !!s.word?.peek) && collapsed;
  const touch = useStore((s) => !!s.word?.touch);
  const layout = useStore((s) => s.word?.ribbonLayout ?? wordSettings(s.settings).ribbon.layout ?? 'topCentre');
  const place = useMemo(() => new Place(layout), [layout]);
  const popupSide = place.popupSide();

  const model = useMemo(() => (tab ? layoutTab(spec, tab) : null), [spec, tab]);
  const right = useMemo(() => (spec.TAB_ROW ?? []).filter((id) => !OWN.test(id)).map((id) => itemOf(spec, id)).filter(Boolean), [spec]);
  const display = useMemo(() => (spec.TAB_ROW ?? []).filter((id) => /\.ribbonDisplayOptions$/.test(id)).map((id) => itemOf(spec, id)).find(Boolean), [spec]);

  const quick = useMemo(() => {
    let n = 0;
    return qat.map((id) => controlOf(spec, id)).filter(Boolean).map((it) => {
      const own = spec.QAT?.includes(it.id) && it.control.keytip == null;
      return own || n >= 9 ? it : { ...it, control: { ...it.control, keytip: String(++n) } };
    });
  }, [spec, qat.join()]); // eslint-disable-line react-hooks/exhaustive-deps

  const firstMap = useMemo(() => new Set((spec.TABS ?? []).filter((t) => t.first).map((t) => t.id)), [spec]);
  const before = useMemo(() => tabs.filter((t) => t.context && firstMap.has(t.id)), [tabs, firstMap]);
  const main = useMemo(() => tabs.filter((t) => !t.context), [tabs]);
  const after = useMemo(() => tabs.filter((t) => t.context && !firstMap.has(t.id)), [tabs, firstMap]);

  const root = useRef(null);
  const box = useRef(null);
  const anchor = useRef(null);
  const [reveal, setReveal] = useState(false);
  const done = () => peek && setWord({ peek: false });
  useOutside(root, peek, () => setWord({ peek: false }));
  useOutside(root, autoHide && reveal, () => setReveal(false));
  const open = !collapsed || peek;
  const { groups, measure, overflow } = useFit(open ? model : null, root, box, layout);

  useEffect(() => {
    if (!autoHide) return undefined;
    const move = (e) => {
      const top = anchor.current?.getBoundingClientRect().top;
      if (top != null && e.clientY >= top && e.clientY <= top + 8) setReveal(true);
    };
    const key = (e) => e.key === 'Escape' && !document.querySelector('[role="menu"]') && setReveal(false);
    window.addEventListener('pointermove', move);
    window.addEventListener('keydown', key);
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('keydown', key);
    };
  }, [autoHide]);

  const clickTab = (id) => {
    pickTab(spec, id);
    if (collapsed) setWord({ peek: !(peek && id === tab) });
  };

  const tabButton = (t) => {
    const Icon = TAB_ICONS[t.id] ?? iconOf(icons, t.icon);
    const active = t.id === tab;
    return (
      <Tip key={t.id} title={t.label} side={popupSide}>
        <button type="button" role="tab" id={`ribbon-tab-${t.id}`} data-tab={t.id} data-keytip={t.keytip} data-label={t.label}
          aria-label={t.label} aria-selected={active && open} tabIndex={active ? 0 : -1} onMouseDown={keepFocus}
          onClick={() => clickTab(t.id)} onDoubleClick={toggleRibbon}
          className={cn(TAB_CLS, t.context && 'text-[var(--ui-accent)]', active && 'bg-accent')}>
          <Icon className="size-4 [stroke-width:1.5]" />
        </button>
      </Tip>
    );
  };

  const tabIsland = (list) => list.length > 0 && (
    <div className={cn(ISLAND, SMALL_ISLAND, HIT)}>{list.map(tabButton)}</div>
  );

  const stack = place.stack(!collapsed);
  const bodyBox = place.body(peek);
  const corner = place.corner();

  const rowParts = (
    <>
      <div className={place.leftPart()}>
        {quick.length > 0 && (
          <div data-qat="" role="toolbar" aria-label="Quick Access Toolbar" className={cn('relative', ISLAND, SMALL_ISLAND, HIT)}>
            {quick.map((it) => <Control key={it.id} item={it} size="small" />)}
          </div>
        )}
        {tabIsland(before)}
      </div>
      {tabIsland(main)}
      <div className={place.rightPart()}>
        {tabIsland(after)}
        <ReadAloudIsland popupSide={popupSide} />
        {right.length > 0 && (
          <div className={cn(ISLAND, SMALL_ISLAND, HIT)}>
            {right.map((it, i) => (
              <Fragment key={it.id}>
                {i > 0 && <span className="mx-0.5 h-6 w-px bg-border" />}
                <Control item={it} size="medium" />
              </Fragment>
            ))}
          </div>
        )}
      </div>
    </>
  );

  const value = { spec, icons, boxes, ctx, done, popupSide };
  const body = model && open && (
    <div role="tabpanel" id="ribbon-panel" aria-labelledby={tab ? `ribbon-tab-${tab}` : undefined}
      data-ribbon-body="" data-overflow={overflow || undefined} className={bodyBox.className} style={bodyBox.style}>
      <div ref={box} onWheel={(e) => { e.currentTarget.scrollLeft += e.deltaY; }}
        className="flex min-w-0 flex-1 items-stretch overflow-x-auto overflow-y-hidden pr-4 [scrollbar-width:none]">
        {groups.map((g) => <Group key={g.id} g={g} />)}
      </div>
      {peek ? (
        <div className={corner}>
          <Tip title="Keep the ribbon open (Ctrl+F1)" side={popupSide}>
            <button type="button" aria-label="Pin the ribbon" data-feature="frame.tabRow.collapse" tabIndex={-1} onMouseDown={keepFocus}
              onClick={toggleRibbon} className="grid size-4 place-items-center rounded-sm text-muted-foreground hover:bg-accent/60">
              <Pin className="size-3" />
            </button>
          </Tip>
        </div>
      ) : display && <DisplayOptions item={display} corner={corner} layout={layout} collapsed={collapsed} popupSide={popupSide} />}
    </div>
  );

  const ribbon = (
    <RibbonContext.Provider value={value}>
      <div ref={root} {...CHROME} data-ribbon="" data-agent-area="toolbar" data-layout={layout}
        data-collapsed={collapsed || undefined} data-touch={touch || undefined}
        onMouseDown={keepBoardFocus}
        onPointerLeave={() => autoHide && !root.current?.querySelector('[data-state="open"]') && setReveal(false)}
        className={cn(place.band(), autoHide && 'absolute inset-x-0 top-0 z-40 shadow-xl')}>
        <div className="flex">
          <div role="tablist" aria-label="Ribbon tabs" className={place.list()}>
            <div className={cn(place.file(), ISLAND, SMALL_ISLAND, HIT)}>
              <Tip title={spec.FILE.label} side={popupSide}>
                <button type="button" data-tab={spec.FILE.id} data-keytip={spec.FILE.keytip} tabIndex={-1}
                  aria-label={spec.FILE.label} onMouseDown={keepFocus} onClick={onFile} className={TAB_CLS}>
                  <FileCog className="size-4 [stroke-width:1.5]" />
                </button>
              </Tip>
            </div>
            {stack ? (
              <div data-ribbon-stack="" className={stack.className} style={stack.style}>{rowParts}</div>
            ) : rowParts}
          </div>
        </div>
        {body}
        {place.bottom() && <CoverProbe />}
        {measure}
      </div>
    </RibbonContext.Provider>
  );
  if (!autoHide) return ribbon;
  return <div ref={anchor} className="relative h-0 shrink-0">{reveal && ribbon}</div>;
}
