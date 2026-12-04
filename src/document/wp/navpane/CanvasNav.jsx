// Floating Navigation pane on a canvas draft (Super-matched NavigationPane): Search island, persisted Headings/Pages/Results
// tabs, lazy live page thumbnails via session.paint, back-to-top arrow, and heading right-click context menu.
import { useEffect, useRef, useState } from 'react';
import { ArrowUp, ChevronDown, ChevronRight, ChevronUp, Search, X } from 'lucide-react';
import { cn } from 'cn';
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Popover, PopoverAnchor, PopoverContent } from '@/components/ui/popover';
import { IconButton } from '../../../app/components/Tip.jsx';
import { useStore } from '../../../app/store.js';
import { NavPane } from '../../NavPane.jsx';
import { findOpts } from './FindOptions.jsx';
import { useEngineValue } from '../../../tooling/engine-value.js';

const TABS = [['headings', 'Headings'], ['pages', 'Pages'], ['results', 'Results']];
const KINDS = {
  graphics: ['graphic', 'Graphics'],
  tables: ['table', 'Tables'],
  equations: ['equation', 'Equations'],
  notes: ['note', 'Footnotes/Endnotes'],
  comments: ['comment', 'Comments'],
};
let seen = 0;
let savedTab = 'headings';
try {
  savedTab = globalThis.sessionStorage?.getItem('ew.navTab') || savedTab;
} catch { /* ignored in node tests */ }
const FRESH = 2000;

const value = async (p) => (await Promise.resolve(p).catch(() => null))?.value ?? null;
const NONE = [];

function persistTab(next) {
  if (next !== 'headings' && next !== 'pages') return;
  savedTab = next;
  try { globalThis.sessionStorage?.setItem('ew.navTab', next); } catch { /* ignored */ }
}

/** The pages and the pages holding `matches` (one caret call per match, on the Pages tab only). */
function usePages(session, matches, on) {
  const [pages, setPages] = useState({ count: 0, hits: new Set() });
  useEffect(() => {
    if (!on) return undefined;
    let live = true;
    (async () => {
      const count = (await Promise.resolve(session.pages()).catch(() => null))?.pages?.length ?? 0;
      const at = await Promise.all(matches.map((m) => Promise.resolve(session.caret(m.start)).catch(() => null)));
      if (live) setPages({ count, hits: new Set(at.filter(Boolean).map((c) => c.page)) });
    })();
    return () => {
      live = false;
    };
  }, [session, matches, on]);
  return pages;
}

const headingOf = (heads, m) => {
  const block = m.start?.path?.[0] ?? -1;
  let at = null;
  for (const h of heads) if (h.block <= block) at = h.id;
  return at;
};

/** Right-click menu for a heading row: Fold/Unfold, Expand/Collapse All, Promote/Demote. */
function HeadingContextMenu({ menu, close, closed, flip, expandAll, collapseAll, session }) {
  if (!menu) return null;
  const { h, kids, x, y } = menu;
  const anchor = { getBoundingClientRect: () => DOMRect.fromRect({ x, y, width: 0, height: 0 }) };
  const isFolded = closed.has(h.id);
  const runOnHeading = async (cmd) => {
    close();
    await Promise.resolve(session.exec('select.range', { anchor: h.pos, focus: h.pos })).catch(() => {});
    await Promise.resolve(session.exec(cmd, {})).catch(() => {});
  };
  const cls = 'flex w-full items-center rounded-md px-2 py-1 text-left text-xs hover:bg-accent/60 disabled:opacity-40';
  return (
    <Popover open onOpenChange={(o) => !o && close()}>
      <PopoverAnchor virtualRef={anchor} />
      <PopoverContent data-nav-headings-menu="" align="start" side="right" className="flex w-44 flex-col p-1">
        <button type="button" disabled={!kids} onClick={() => { flip(h.id); close(); }} className={cls}>
          {isFolded ? 'Expand' : 'Collapse'}
        </button>
        <button type="button" onClick={() => { expandAll(); close(); }} className={cls}>Expand All Headings</button>
        <button type="button" onClick={() => { collapseAll(); close(); }} className={cls}>Collapse All Headings</button>
        <div className="my-1 h-px bg-border" />
        <button type="button" disabled={h.level <= 1} onClick={() => runOnHeading('para.promote')} className={cls}>Promote</button>
        <button type="button" disabled={h.level >= 9} onClick={() => runOnHeading('para.demote')} className={cls}>Demote</button>
      </PopoverContent>
    </Popover>
  );
}

/** Headings as a tree, each with its pane fold and heading right-click context menu. */
function HeadingsTab({ session, heads, hitHeads, searching }) {
  const [closed, setClosed] = useState(() => new Set());
  const [menu, setMenu] = useState(null);
  if (!heads.length) {
    return <p className="px-3 py-1 text-muted-foreground">Create an interactive outline of your document by applying heading styles.</p>;
  }
  const rows = [];
  let hideBelow = Infinity;
  heads.forEach((h, i) => {
    if (h.level > hideBelow) return;
    hideBelow = Infinity;
    const kids = heads[i + 1]?.level > h.level;
    if (kids && closed.has(h.id)) hideBelow = h.level;
    rows.push({ h, kids });
  });
  const flip = (id) => setClosed((c) => {
    const n = new Set(c);
    if (n.has(id)) n.delete(id);
    else n.add(id);
    return n;
  });
  const expandAll = () => setClosed(new Set());
  const collapseAll = () => {
    const next = new Set();
    heads.forEach((h, i) => { if (heads[i + 1]?.level > h.level) next.add(h.id); });
    setClosed(next);
  };
  return (
    <>
      <ol data-nav-headings="" data-canvas="" className="flex flex-col px-1 pb-14">
        {rows.map(({ h, kids }) => (
          <li key={h.id} className="flex items-center" style={{ paddingLeft: (h.level - 1) * 10 }}>
            <button type="button" aria-label={closed.has(h.id) ? 'Expand' : 'Collapse'} disabled={!kids} onClick={() => flip(h.id)}
              className="grid size-5 shrink-0 place-items-center text-muted-foreground disabled:invisible [&_svg]:size-3.5">
              {closed.has(h.id) ? <ChevronRight /> : <ChevronDown />}
            </button>
            <button type="button" data-nav-heading={h.id} data-level={h.level} data-folded={h.folded || undefined}
              onClick={() => session.exec('select.range', { anchor: h.pos, focus: h.pos })}
              onContextMenu={(e) => { e.preventDefault(); setMenu({ h, kids, x: e.clientX, y: e.clientY }); }}
              className={cn('min-w-0 flex-1 truncate rounded-sm px-1.5 py-1 text-left hover:bg-accent', searching && hitHeads.has(h.id) && 'bg-amber-200/60 dark:bg-amber-500/30')}>
              {h.text || 'Heading'}
            </button>
          </li>
        ))}
      </ol>
      <HeadingContextMenu menu={menu} close={() => setMenu(null)} closed={closed} flip={flip} expandAll={expandAll} collapseAll={collapseAll} session={session} />
    </>
  );
}

/** Lazy live page thumbnail painted with `session.paint(page, scale)`. */
function PageThumb({ session, index, hit, onClick }) {
  const btnRef = useRef(null);
  const canvasRef = useRef(null);
  const [drawn, setDrawn] = useState(false);

  useEffect(() => {
    setDrawn(false);
    const el = btnRef.current;
    if (!el || typeof session?.paint !== 'function') return undefined;
    let cancelled = false;
    const draw = () => {
      Promise.resolve(session.paint(index, 0.2)).then((r) => {
        if (cancelled || !r || !canvasRef.current) return;
        const c = canvasRef.current;
        c.width = r.width;
        c.height = r.height;
        c.getContext('2d')?.putImageData(new ImageData(new Uint8ClampedArray(r.pixels), r.width, r.height), 0, 0);
        setDrawn(true);
      }).catch(() => {});
    };
    if (typeof IntersectionObserver === 'undefined') {
      draw();
      return () => { cancelled = true; };
    }
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        io.disconnect();
        draw();
      }
    }, { threshold: 0.05 });
    io.observe(el);
    return () => { cancelled = true; io.disconnect(); };
  }, [session, index]);

  return (
    <button ref={btnRef} type="button" data-nav-page={index} data-hit={hit || undefined} onClick={onClick}
      className={cn('relative flex aspect-[3/4] w-full flex-col items-center justify-end overflow-hidden rounded-sm border bg-white text-xs text-neutral-700 hover:border-ring',
        hit && 'border-amber-500 ring-1 ring-amber-500')}>
      <canvas ref={canvasRef} className={cn('h-full w-full object-contain', !drawn && 'hidden')} />
      <span className="relative z-10 w-full bg-background/85 py-0.5 text-center text-[11px] text-foreground">{index + 1}</span>
    </button>
  );
}

function PagesTab({ session, pages, searching }) {
  return (
    <ol data-nav-pages="" data-canvas="" className="grid grid-cols-2 gap-2 px-3 pb-14">
      {Array.from({ length: pages.count }, (_, i) => (
        <li key={i}>
          <PageThumb session={session} index={i} hit={searching && pages.hits.has(i)}
            onClick={() => session.exec('edit.goto', { page: i + 1 })} />
        </li>
      ))}
    </ol>
  );
}

function ResultsTab({ matches, index, pick, searching }) {
  if (!searching) {
    return <p className="px-3 py-1 text-muted-foreground">Search for text, or use the magnifier to find pictures, tables, equations, notes and comments.</p>;
  }
  if (!matches.length) return <p className="px-3 py-1 text-muted-foreground">No matches.</p>;
  return (
    <ol data-nav-results="" data-canvas="" className="flex flex-col gap-0.5 px-1 pb-14">
      {matches.map((m, i) => (
        <li key={i}>
          <button type="button" data-nav-result={i} aria-current={i === index || undefined} onClick={() => pick(i)}
            className={cn('block w-full rounded-sm px-2 py-1 text-left hover:bg-accent', i === index && 'bg-accent')}>
            {m.snippet ? <>{m.snippet.before}<b>{m.snippet.term}</b>{m.snippet.after}</> : <b>{m.label}</b>}
          </button>
        </li>
      ))}
    </ol>
  );
}

export function CanvasNav({ ctx }) {
  const session = ctx.engine;
  const [tab, setTab] = useState(() => savedTab);
  const [text, setText] = useState('');
  const [found, setFound] = useState({ query: '', kind: null, matches: [], index: -1 });
  const [scrolled, setScrolled] = useState(false);
  const box = useRef(null);
  const listRef = useRef(null);
  const frame = useRef(0);
  const ask = useStore((s) => s.word?.navSearch);
  const opts = findOpts(ctx.settings?.word);
  const heads = useEngineValue(session, 'nav.headings') ?? NONE;
  const searching = !!(found.query || found.kind);
  const pages = usePages(session, found.matches, tab === 'pages');

  const chooseTab = (id) => {
    setTab(id);
    persistTab(id);
  };

  const light = (on, s = session) => Promise.resolve(s?.exec('edit.advancedFind', { highlight: on })).catch(() => {});
  const pick = (matches, i) => {
    const m = matches[i];
    if (!m) return;
    setFound((f) => ({ ...f, index: i }));
    session.exec('select.range', { anchor: m.start, focus: m.end ?? m.start });
  };
  const run = async (q) => {
    if (!q) {
      light(false);
      return setFound({ query: '', kind: null, matches: [], index: -1 });
    }
    const r = await Promise.resolve(session.exec('edit.find', {
      text: q, snippets: true, matchCase: !!opts.matchCase, wholeWord: !!opts.wholeWord,
      wildcards: !!opts.wildcards, matchPrefix: !!opts.prefix, matchSuffix: !!opts.suffix,
      ignorePunct: !!opts.ignorePunct, ignoreSpace: !!opts.ignoreSpace,
    })).catch(() => null);
    const matches = r?.ok ? r.value?.matches ?? [] : [];
    setFound({ query: q, kind: null, matches, index: matches.length ? 0 : -1 });
    light(opts.highlightAll !== false);
    if (matches.length) pick(matches, 0);
  };
  const type = (q) => {
    setText(q);
    if (opts.incremental === false) return;
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => run(q));
  };
  const clear = () => {
    cancelAnimationFrame(frame.current);
    setText('');
    setFound({ query: '', kind: null, matches: [], index: -1 });
    light(false);
  };
  const step = (d) => found.matches.length && pick(found.matches, (found.index + d + found.matches.length) % found.matches.length);
  const findKind = async (k) => {
    setText('');
    light(false);
    const [kind, label] = KINDS[k];
    const list = (await value(session.query('edit.findObjects', { kind }))) ?? [];
    const matches = list.map((o) => ({ start: o.pos, end: o.pos, label }));
    setFound({ query: '', kind: k, matches, index: matches.length ? 0 : -1 });
    setTab('results');
    if (matches.length) pick(matches, 0);
  };

  useEffect(() => {
    if (!ask?.n || ask.n <= seen || !box.current || !(Date.now() - (ask.at ?? 0) < FRESH)) return;
    seen = ask.n;
    setTab('results');
    box.current.focus();
    if (ask.seed != null) {
      setText(ask.seed);
      run(ask.seed);
    }
    box.current.select();
  }, [ask?.n]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => () => light(false, session), [session]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => () => cancelAnimationFrame(frame.current), []);

  const status = !searching ? null : found.matches.length ? `Result ${found.index + 1} of ${found.matches.length}` : 'No matches';
  const kindLabel = found.kind ? KINDS[found.kind][1] : null;
  const hitHeads = new Set(found.matches.map((m) => headingOf(heads, m)).filter((x) => x != null));
  const options = async () => {
    const r = await ctx.dialog('findOptions', { value: opts });
    if (r && found.query) run(found.query);
  };
  const onKey = (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      if (text !== found.query) run(text);
      else step(e.shiftKey ? -1 : 1);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      clear();
    }
  };
  const visibleTabs = searching ? TABS : TABS.slice(0, 2);

  return (
    <nav aria-label="Navigation pane" data-nav-pane="" data-canvas="" className="relative flex min-h-0 flex-1 flex-col text-sm">
      <div className="flex items-center gap-1 px-2 pb-1">
        <div className="flex h-8 min-w-0 flex-1 items-center rounded-island border bg-background/80 focus-within:ring-1 focus-within:ring-ring">
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <button type="button" data-nav-search-menu="" aria-label="Search for more things"
                className="inline-flex h-8 w-10 shrink-0 items-center justify-center gap-0.5 rounded-md text-muted-foreground hover:bg-accent hover:text-foreground [&_svg]:size-3.5">
                <Search />
                <ChevronDown className="size-3" />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" className="min-w-48">
              <DropdownMenuItem onSelect={options}>Options...</DropdownMenuItem>
              <DropdownMenuItem onSelect={() => ctx.run('home.editing.find.advancedFind')}>Advanced Find...</DropdownMenuItem>
              <DropdownMenuItem onSelect={() => ctx.run('home.editing.replace')}>Replace...</DropdownMenuItem>
              <DropdownMenuItem onSelect={() => ctx.run('home.editing.find.goTo')}>Go To...</DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuLabel>Find</DropdownMenuLabel>
              {Object.entries(KINDS).map(([k, [, label]]) => (
                <DropdownMenuItem key={k} data-nav-kind={k} onSelect={() => findKind(k)}>{label}</DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
          <input ref={box} data-nav-search="" type="search" value={text} placeholder={kindLabel ? `Finding ${kindLabel.toLowerCase()}` : 'Search document'}
            aria-label="Search document" onChange={(e) => type(e.target.value)} onKeyDown={onKey}
            className="h-full min-w-0 flex-1 bg-transparent px-1 outline-none [&::-webkit-search-cancel-button]:hidden" />
          {searching || text ? <IconButton label="Clear search" onClick={clear}><X /></IconButton> : null}
        </div>
      </div>
      {status && (
        <div className="flex items-center justify-between px-3 pb-1 text-xs text-muted-foreground">
          <span data-nav-status="">{status}</span>
          <span className="flex">
            <IconButton label="Previous result" disabled={!found.matches.length} onClick={() => step(-1)}><ChevronUp /></IconButton>
            <IconButton label="Next result" disabled={!found.matches.length} onClick={() => step(1)}><ChevronDown /></IconButton>
          </span>
        </div>
      )}
      <div className="flex items-center justify-between border-b px-3">
        <div role="tablist" aria-label="Navigation" className="flex gap-3">
          {visibleTabs.map(([id, label]) => (
            <button key={id} type="button" role="tab" data-nav-tab={id} aria-selected={tab === id} onClick={() => chooseTab(id)}
              className={cn('-mb-px border-b-2 py-1', tab === id ? 'border-primary font-medium text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground')}>
              {label}
            </button>
          ))}
        </div>
        {scrolled && (
          <IconButton label="Back to top" data-feature="navpane.top"
            onClick={() => { listRef.current?.scrollTo({ top: 0, behavior: 'smooth' }); session.exec('edit.goto', { page: 1 }); }}>
            <ArrowUp />
          </IconButton>
        )}
      </div>
      <div ref={listRef} role="tabpanel" onScroll={(e) => setScrolled(e.currentTarget.scrollTop > 40)}
        className="flex min-h-0 flex-1 flex-col overflow-y-auto pt-1">
        {tab === 'headings' && <HeadingsTab session={session} heads={heads} hitHeads={hitHeads} searching={searching} />}
        {tab === 'pages' && <PagesTab session={session} pages={pages} searching={searching} />}
        {tab === 'results' && <ResultsTab matches={found.matches} index={found.index} pick={(i) => pick(found.matches, i)} searching={searching} />}
      </div>
    </nav>
  );
}

/** The pane 'navigation': this one on a canvas draft, the DOM editor's otherwise. */
export function NavigationPane(props) {
  return props.ctx?.engine ? <CanvasNav {...props} /> : <NavPane {...props} />;
}
