import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { cn } from 'cn';
import { ArrowUp, Ban, Bot, Brain, Check, CircleAlert, ImagePlus, MessageSquare, MessageSquarePlus, Mic, Search, Square, X } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Dot } from '@/components/ui/dot';
import { DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { SelectButton } from '@/components/ui/select';
import { Spinner } from '@/components/ui/spinner';
import { canvasEditor } from '../../canvas.js';
import { activeBoard } from '../../whiteboard.js';
import { openSettings, refocusEditor, setupOpen, toggleToolSearch } from '../actions.js';
import { assistantMode } from '../commands/tool-sets.mjs';
import { AgentAsk } from '../components/AgentAsk.jsx';
import { IconButton, Tip } from '../components/Tip.jsx';
import { joinText } from '../dictation/core.mjs';
import { DictationButton, hold } from '../dictation/Dictation.jsx';
import { pttDown, pttUp, toggleDictation, useDictation, warm as warmDictation } from '../dictation/dictation.js';
import { can } from '../gates.mjs';
import { wordKeyWins } from '../../document/word/keys.js';
import { keyIs } from '../keybinds.js';
import { motion } from '../motion.js';
import { getState, setState, useStore, WORKER } from '../store.js';
import { afterSlide } from '../sliding.js';
import { useViewportBox, viewportRect } from '../viewport.js';
import { MAC } from '../../platform.mjs';
import {
  ASSISTANT_DEFAULTS, clearPending, cliEfforts, closeChat, CTX, MODEL_FIELD, modelChoices, newChat,
  pickModel, refreshStatus, saveAssistant, send, setThinking, stop, EFFORTS,
  thinkingEffort, toggleChat, usable, useAssistant,
} from './assistant.js';
import { BackgroundPane } from './BackgroundPane.jsx';
import { captureSelectionNow } from './capture.js';
import { autoPill, chatEditor, dictateInto, dropWaves, imageAttachment, inlineOf, partsOf, PILL_CLASS } from './chat-input.js';
import { Markdown } from './Markdown.jsx';
import { anchorPanel, dragPanel, placePanel } from './panel.mjs';

// The assistant's chat chrome (SPEC §7i; automation plan §13.4), mounted once in the main column's area (App.jsx) after the
// dictation chrome: the right island (the dictation mic button and the chat button, each once its feature is set up), the
// panel (floating over the page in its viewport, movable and resizable from its corners, anchored to the nearer viewport
// edges; never changes [data-viewport]).

const rem = () => parseFloat(getComputedStyle(document.documentElement).fontSize) || 13;
const keep = (e) => e.preventDefault(); // buttons that never take the focus
const MODE_BADGE = { ask: 'Ask first', readonly: 'Read only', all: 'Allow all' }; // the permission mode when it is not Standard
const CORNER = 10; // px from a corner that resizes
const privacy = (label = 'Google (Gemini API)') => `What you send, attachments and pictures included, goes to ${label}.`; // status().providerLabel

/** The right island: tool search, the dictation mic and the chat button stacked at the page viewport's bottom-right corner, on
 * every page alike (the user, 2026-10-28; a workspace's 1rem from its right edge, clear of its scrollbars). Each shows once its
 * feature is set up (`chat`: an assistant that can run); with neither the island stays in place unseen, as the chat panel is
 * placed from it. The corner is the viewport box's, so a Document's right or bottom pane moves the island off its own edge, as
 * the left pane moves the board rail. */
function RightIsland({ islandRef, chat }) {
  const a = useAssistant();
  const workspace = !can('view.editor', { view: useStore((s) => s.view) });
  const box = useViewportBox(true);
  const Icon = a.turn ? Bot : MessageSquare;
  const corner = box && { right: `calc(${box.right}px + ${workspace ? '1rem' : '0.5rem'})`, bottom: `calc(${box.bottom}px + 0.75rem)` };
  return (
    <div ref={islandRef} data-chat-island data-right-island style={corner ?? undefined}
      className="absolute right-2 bottom-3 z-30 flex flex-col gap-1 rounded-island border bg-island p-1 shadow-xl">
      {/* The tools stack away from the assistant's button, the anchor at the bottom: tool search, then dictation; one that is off
          leaves no gap. */}
      <IconButton label="Tool search" keybind="app.toolSearch" size="regular" tip={{ side: 'left' }} onMouseDown={keep}
        onClick={() => toggleToolSearch()}>
        <Search />
      </IconButton>
      <DictationButton size="regular" side="left" />
      {chat && (
        <IconButton label="Assistant" keybind="app.assistant" size="regular" tip={{ side: 'left' }} aria-expanded={a.open}
          aria-controls="assistant-panel" data-chat-button onMouseDown={keep} onClick={() => toggleChat()}>
          <Icon />
        </IconButton>
      )}
    </div>
  );
}

/** The main column's area, the page's viewport, the right island and the toolbar island (or null) as client rects, measured
 * again when the view, the window, the area, the viewport or either island changes size. */
function useFrame(islandRef) {
  const view = useStore((s) => s.view);
  const [frame, setFrame] = useState(null);
  useLayoutEffect(() => {
    const box = islandRef.current.parentElement;
    const bar = box.querySelector('[data-agent-area="toolbar"]:not([data-ribbon])'); // a Document's tools island is at the left edge; it has no bottom island
    const measure = () => {
      if (afterSlide(measure)) return; // the panel keeps its right and bottom gaps while the sidebar slides (sliding.js)
      const v = viewportRect();
      setFrame({ box: box.getBoundingClientRect(), vp: v, btn: islandRef.current.getBoundingClientRect(), bar: bar?.isConnected ? bar.getBoundingClientRect() : null });
    };
    measure();
    const ro = new ResizeObserver(measure);
    for (const el of [box, viewportRect().el, islandRef.current, bar]) if (el) ro.observe(el);
    addEventListener('resize', measure);
    return () => {
      ro.disconnect();
      removeEventListener('resize', measure);
    };
  }, [view]);
  return frame;
}

/** The model for the header: the provider's model, or a server's host when it names none. */
const modelName = (st) => st?.model?.label ?? (st?.url ? new URL(st.url).host : '');

function StatusDot({ server }) {
  const [title, color] = server ? ['Ready', 'var(--success)'] : ['Not set up', null];
  return <Dot role="img" aria-label={title} title={title} data-status={server?.state ?? 'none'} color={color} />;
}

/** How full the model's context is: the last request's prompt + completion tokens over the model's context window (`window`,
 * status().ctx: the provider's window, a server's n_ctx, a Google model's input limit; a compaction runs at 80 %, SPEC
 * §7i Context). */
function ContextRing({ usage, window }) {
  const used = usage?.used ?? 0;
  const ctx = window || usage?.ctx || CTX;
  const f = Math.min(1, used / ctx);
  const C = 2 * Math.PI * 6;
  const label = `${used.toLocaleString('en-US')} / ${ctx.toLocaleString('en-US')} tokens`;
  const level = f >= 0.9 ? 'high' : f >= 0.7 ? 'warn' : 'ok';
  return (
    <Tip title={label} side="top">
      <span role="img" aria-label={label} data-context-ring={level}
        className={cn('flex size-8 items-center justify-center', { ok: 'text-muted-foreground', warn: 'text-warning', high: 'text-destructive' }[level])}>
        <svg viewBox="0 0 16 16" className="size-4 -rotate-90" aria-hidden>
          <circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" strokeOpacity="0.25" strokeWidth="2" />
          <circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" strokeWidth="2" strokeDasharray={C} strokeDashoffset={C * (1 - f)} />
        </svg>
      </span>
    </Tip>
  );
}

function Message({ m, dim }) {
  if (m.role === 'divider') {
    return (
      <div data-role="divider" className={cn('flex items-center gap-2 text-xs text-muted-foreground', dim && 'opacity-50')}>
        <span className="h-px flex-1 bg-border" />
        {m.pending && <Spinner className="size-3.5" />}{m.text}
        <span className="h-px flex-1 bg-border" />
      </div>
    );
  }
  if (m.role === 'user') {
    // Its attachments as a row above its text, as they sat in the tray (an image as its thumbnail); older messages kept pills inline.
    const atts = m.parts?.filter((p) => typeof p !== 'string') ?? [];
    const words = m.parts ? m.parts.filter((p) => typeof p === 'string').join('').trim() : m.text;
    return (
      <div data-role="user" className={cn('ml-8 grid gap-1.5 self-end rounded-lg bg-secondary px-2.5 py-1.5 select-text', dim && 'opacity-50')}>
        {atts.length > 0 && (
          <div className="flex flex-wrap gap-1">
            {atts.map((p, i) => (p.thumb
              ? <img key={i} data-pill src={p.thumb} alt={p.label} title={p.label} className="h-12 max-w-24 rounded-md border object-cover" />
              : <span key={i} data-pill className={cn(PILL_CLASS, 'bg-background/60')}>{p.label}</span>))}
          </div>
        )}
        {words && <div className="break-words whitespace-pre-wrap">{words}</div>}
      </div>
    );
  }
  if (m.role === 'step') {
    const s = m.step ?? {};
    const Icon = s.ok ? Check : s.code === 'denied' ? Ban : CircleAlert;
    return (
      <div data-role="step" data-ok={s.ok} data-suggested={s.suggested ? '' : undefined} className={cn('flex min-h-6 items-center gap-1.5 text-xs text-muted-foreground', dim && 'opacity-50')}>
        {/* A change that waits as a suggestion (docs/wiki/suggestions.md): a yellow dot in place of the check. */}
        {s.suggested && s.ok
          ? <span className="flex size-3.5 shrink-0 items-center justify-center"><Dot color="var(--suggest)" /></span>
          : <Icon className={cn('size-3.5 shrink-0', !s.ok && s.code !== 'denied' && 'text-destructive')} />}
        <span className="min-w-0 flex-1 truncate" title={s.summary}>{s.title}{s.summary ? `: ${s.summary}` : ''}</span>
        {s.show && <Button variant="ghost" size="xs" onMouseDown={keep} onClick={s.show}>Show</Button>}
        {s.reject && <Button variant="ghost" size="xs" onMouseDown={keep} onClick={s.reject}>Reject</Button>}
        {s.rejected && <span className="px-2">Rejected</span>}
        {s.undo && <Button variant="ghost" size="xs" onMouseDown={keep} onClick={s.undo}>Undo</Button>}
        {s.undone && <span className="px-2">Undone</span>}
      </div>
    );
  }
  if (!m.text && !m.streaming && !m.reasoning && !m.error) return null; // a completion that only called a tool
  return (
    <div data-role="assistant" className={cn('mr-4 grid gap-1 select-text', dim && 'opacity-50')}>
      {m.reasoning && (
        <details data-reasoning className="rounded-md border px-2 py-1 text-xs text-muted-foreground">
          <summary className="cursor-pointer select-none">Reasoning</summary>
          <div className="mt-1 break-words whitespace-pre-wrap">{m.reasoning}</div>
        </details>
      )}
      {(m.text || m.streaming) && (
        <Markdown text={m.text}>
          {m.streaming && <span data-caret aria-hidden className="inline-block h-[1em] w-[0.45em] animate-pulse bg-foreground/70" />}
        </Markdown>
      )}
      {m.error && <p className="text-destructive">{m.error}</p>}
      {/* A turn paused at its token limit (loop.js paused): Continue resumes it with a fresh budget. */}
      {m.resume && <Button data-chat-continue variant="outline" size="xs" className="justify-self-start" onMouseDown={keep} onClick={m.resume}>Continue</Button>}
    </div>
  );
}

/** The header's model menu (2026-10-08): the model of the next request among modelChoices (Settings > Assistant enables Qwen
 * Cloud's), saved at once. With one choice it is the model's name only. */
function ModelMenu({ edRef, name, cli }) {
  const a = { ...ASSISTANT_DEFAULTS, ...useStore((s) => s.settings?.assistant) }; // a settings file may predate the Qwen fields
  const choices = modelChoices(a, cli);
  const current = `${a.provider}|${a[MODEL_FIELD[a.provider]]}`;
  const label = choices.find(([p, id]) => `${p}|${id}` === current)?.[2] ?? name;
  if (choices.length < 2) return name ? <span data-model-name className="min-w-0 truncate text-xs text-muted-foreground" title={name}>{name}</span> : null;
  return (
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger asChild>
        <SelectButton size="xs" data-model-name aria-label="Model" onMouseDown={keep} className="min-w-0">
          <span className="truncate">{label}</span>
        </SelectButton>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-64" data-model-menu
        onCloseAutoFocus={(e) => { if (edRef.current) { e.preventDefault(); edRef.current.commands.focus(); } }}
        onKeyDown={(e) => e.key === 'Escape' && e.stopPropagation()}>
        {choices.map(([p, id, text]) => (
          <DropdownMenuCheckboxItem key={`${p}|${id}`} checked={`${p}|${id}` === current} onCheckedChange={() => {
            if (cli && p === cli.id && cli.modelEfforts && Object.hasOwn(cli.modelEfforts, id)) {
              const effField = `${cli.id}Effort`;
              if (a[effField] && !cliEfforts(cli, id).includes(a[effField])) {
                saveAssistant({ provider: p, [MODEL_FIELD[p]]: id, [effField]: '' }).then(refreshStatus);
                return;
              }
            }
            pickModel(p, id);
          }}>
            <span className="grid"><span>{text}</span>{id && text !== id && <span className="text-xs text-muted-foreground">{id}</span>}</span>
          </DropdownMenuCheckboxItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** The header's Thinking menu (settings.assistant.thinking, saved at once, kept across chats and restarts): the brain looks pressed
 * at Low, Medium or High. Closing it puts the focus back in the text box; Esc in it closes the menu only, not the panel. */
function ThinkingMenu({ edRef, cli }) {
  const conf = useStore((s) => s.settings?.assistant);
  // Claude Code, Codex, or Antigravity: Default (the CLI's own) and its permitted efforts, saved in <id>Effort.
  const field = cli && `${cli.id}Effort`;
  const model = cli ? conf?.[MODEL_FIELD[cli.id]] || '' : '';
  const efforts = cli ? cliEfforts(cli, model) : [];
  const fixed = !!cli && !!model && !!cli.modelEfforts && Object.hasOwn(cli.modelEfforts, model) && efforts.length === 0;
  const effort = cli ? (fixed ? '' : conf?.[field] || '') : thinkingEffort(conf?.thinking);
  const provider = conf?.provider; // EFFORTS' fourth to sixth fields: Gemini, DeepSeek, Qwen Cloud
  const items = cli ? (fixed ? [['', 'Fixed by model', `${cli.label} sets effort for this model`]] : [['', 'Default', `${cli.label} decides`], ...efforts.map((id) => [id, id[0].toUpperCase() + id.slice(1), ''])])
    : EFFORTS.map(([id, label, line, gemini, deepseek, qwen]) => [id, label, { deepseek, google: gemini, qwen }[provider] ?? line]);
  const pick = (id) => (cli ? saveAssistant({ [field]: id }) : setThinking(id));
  const auto = cli ? '' : 'auto';
  const refocus = (e) => {
    if (!edRef.current) return;
    e.preventDefault();
    edRef.current.commands.focus();
  };
  return (
    <DropdownMenu modal={false}>
      <IconButton label="Thinking" slot={DropdownMenuTrigger} tip={{ side: 'top' }} data-thinking={effort} onMouseDown={keep}
        className={effort !== auto ? 'bg-accent hover:bg-accent' : undefined}>
        <Brain />
      </IconButton>
      <DropdownMenuContent align="end" className="w-72" data-thinking-menu onCloseAutoFocus={refocus}
        onKeyDown={(e) => e.key === 'Escape' && e.stopPropagation()}>
        {items.map(([id, label, line]) => (
          <DropdownMenuCheckboxItem key={id} checked={id === effort} onCheckedChange={() => pick(id)}>
            <span className="grid"><span>{label}</span>{line && <span className="text-xs text-muted-foreground">{line}</span>}</span>
          </DropdownMenuCheckboxItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

let unsent = null; // the text box's content (TipTap JSON) while the panel is closed
let unsentAtts = []; // the tray's attachments while the panel is closed
const MAX_IMAGES = 6; // images in one message (each is about 1,000 tokens or more). ponytail: a fixed cap, a setting if it bites
const BOX = 'max-h-[calc(4lh+0.75rem)] min-h-8 w-full overflow-y-auto rounded-md border border-input bg-background/60 px-2 py-1.5 text-sm break-words '
  + 'outline-none focus-visible:border-ring dark:bg-input/30';

function ChatPanel({ islandRef, closing, onClosed }) {
  const a = useAssistant();
  const frame = useFrame(islandRef);
  const conf = useStore((s) => s.settings?.assistant);
  const stored = conf?.panel ?? null;
  const [live, setLive] = useState(null); // the rect while dragged or resized, until the anchored place is saved
  const [empty, setEmpty] = useState(true); // nothing to send
  const [blank, setBlank] = useState(true); // nothing at all in the text box: the placeholder shows
  const [locked, setLocked] = useState(false); // read-only while the dictated text is transcribed
  const panelRef = useRef(null);
  const shownPart = useRef(0); // how far open (0 to 1) a sequence was when it turned round
  const scrollRef = useRef(null);
  const boxRef = useRef(null);
  const edRef = useRef(null); // the text box's editor (chat-input.js)
  const autoRef = useRef(null); // its selection attachment (chat-input.js autoPill)
  // The tray above the text box (2026-10-07): the message's attachments, the selection's and tool search's and the user's images.
  const [atts, setAtts] = useState(() => unsentAtts);
  const attsRef = useRef(atts);
  const tray = useRef({ get: () => attsRef.current, set: (list) => { attsRef.current = list; setAtts(list); } }).current;
  const fileRef = useRef(null);
  const imagesRef = useRef(null); // addImages, for the text box's paste and drop
  const editor = useStore((st) => st.editor); // the draft's editor, whose selection the pill follows
  // The title of the draft the assistant last wrote to in the background this turn (§7i Background drafts), for the status line.
  const working = useStore((st) => (st.bgWrites.length ? st.drafts.find((d) => d.id === st.bgWrites.at(-1))?.title || 'Untitled draft' : ''));
  // The draft in the background window of computer use (§7i Background window) and whether its pane shows.
  const worker = useStore((st) => st.worker?.title ?? null);
  const pane = useStore((st) => st.workerPane);
  const submitRef = useRef(null);
  const drag = useRef(null);
  const stick = useRef(true); // kept at the end while text streams, unless the user scrolled up
  const [mic, setMic] = useState(null); // the mic's dictation session {recording, error, ...}, kept until the next press
  const dictation = useRef(null); // the waveform's session in the text box (dictateInto), until the final text replaces it
  const macMic = useDictation().recording; // the Mac: macOS Dictation is on (dictation.js systemDictation)
  const held = useRef(false); // the mic is held: closing the panel meanwhile releases it (the button's capture is lost unseen)
  const s = a.status;
  const srv = s?.server;
  const ready = usable(s);
  const hasBox = !!frame && ready;
  useEffect(() => { // the text box, opened for typing; its content kept while the panel is closed
    if (!hasBox) return undefined;
    const changed = (e) => {
      setEmpty(!partsOf(e.state.doc).length);
      setBlank(e.isEmpty);
    };
    const ed = (edRef.current = chatEditor({
      element: boxRef.current, content: unsent, submit: () => submitRef.current(), onChange: changed, onImages: (files) => imagesRef.current?.(files),
      attributes: { 'aria-label': 'Message', 'aria-placeholder': 'Message the assistant', class: BOX },
    }));
    autoRef.current = autoPill(ed, captureSelectionNow, tray); // before the focus below: opening the panel attaches the selection
    changed(ed);
    ed.commands.focus('end');
    return () => {
      dropWaves(ed);
      unsent = ed.getJSON();
      unsentAtts = attsRef.current;
      ed.destroy();
      edRef.current = null;
      autoRef.current = null;
      dictation.current = null;
      setLocked(false);
    };
  }, [hasBox]);
  useEffect(() => { // tool search asked while a turn ran: its message waits, the attachments in the tray and the words in the box
    const ed = edRef.current;
    if (!a.pending || !ed) return;
    const keyOf = (x) => `${x.kind}|${x.body}`;
    const keys = new Set(tray.get().map(keyOf));
    const more = a.pending.filter((p) => typeof p !== 'string' && !keys.has(keyOf(p))).map((p) => ({ ...p, id: p.id ?? crypto.randomUUID() }));
    if (more.length) tray.set([...tray.get(), ...more]);
    const words = a.pending.filter((p) => typeof p === 'string').join('').trim();
    if (words) ed.chain().focus('end').insertContent([...(ed.isEmpty ? [] : [{ type: 'text', text: ' ' }]), ...inlineOf([words])]).run();
    else ed.commands.focus('end');
    clearPending();
  }, [a.pending, hasBox]);
  useEffect(() => { // the pill follows the selection: the draft's, the active board's items, the canvas being edited
    const auto = autoRef.current;
    if (!auto) return undefined;
    let offBoard = () => {};
    const onBoard = () => {
      offBoard();
      offBoard = (canvasEditor.get()?.board ?? activeBoard.get())?.subscribe(auto.follow) ?? (() => {});
      auto.follow();
    };
    editor?.on('selectionUpdate', auto.follow);
    const offs = [activeBoard.subscribe(onBoard), canvasEditor.subscribe(onBoard)];
    onBoard();
    return () => {
      editor?.off('selectionUpdate', auto.follow);
      offs.forEach((off) => off());
      offBoard();
    };
  }, [hasBox, editor]);
  useEffect(() => { refreshStatus(); }, [conf]); // Settings changed it meanwhile
  useEffect(() => () => { if (held.current) pttUp(); }, []);
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [a.messages, !!frame, ready]);
  // The open sequence (motion.js 'panel'): a pill in the panel's bottom-right corner (by the right island) grows to the panel's
  // width and height at once, out from the island on the diagonal (the user, 2026-10-28: widening first and rising after made the
  // widening a jump), then its contents fade in. Closing plays it backwards
  // and then unmounts it (onClosed). Turning round midway (closed while opening, opened while closing) carries on from where
  // it is; a reopen of the closing panel also gives the text box the focus back (closing gave it to the draft).
  useLayoutEffect(() => {
    const el = panelRef.current;
    const ms = motion('panel');
    if (!closing) edRef.current?.commands.focus('end'); // null on the first open: the box focuses itself as it mounts
    if (!el || !ms) {
      shownPart.current = 0;
      if (closing) onClosed();
      return undefined;
    }
    const pill = `${2.5 * rem()}px`;
    const round = `${1.25 * rem()}px`; // the pill's: half its height (a larger one turns the rising pill round)
    const radius = getComputedStyle(el).borderRadius;
    const play = (target, keyframes) => target.animate(keyframes, { duration: ms, easing: 'ease-in-out', fill: 'both', direction: closing ? 'reverse' : 'normal' });
    const anims = [
      play(el, [
        { clipPath: `inset(calc(100% - ${pill}) 0 0 calc(100% - ${pill}) round ${round})`, opacity: 0 },
        { clipPath: `inset(calc(100% - ${pill}) 0 0 calc(100% - ${pill}) round ${round})`, opacity: 1, offset: 0.12 },
        { clipPath: `inset(0 0 0 0 round ${radius})`, opacity: 1 },
      ]),
      ...[...el.children].map((child) => play(child, [{ opacity: 0 }, { opacity: 0, offset: 0.7 }, { opacity: 1 }])),
    ];
    const part = shownPart.current;
    if (part) anims.forEach((x) => { x.currentTime = (closing ? 1 - part : part) * ms; });
    // Open: the finished sequence is dropped, so no clip stays (it would cut off the shadow); closed: it holds until unmounted.
    Promise.all(anims.map((x) => x.finished)).then(() => (closing ? onClosed() : anims.forEach((x) => x.cancel())), () => {});
    return () => {
      const t = anims[0].playState === 'running' ? anims[0].currentTime / ms : null;
      shownPart.current = t === null ? 0 : closing ? 1 - t : t;
      anims.forEach((x) => x.cancel());
    };
  }, [closing, !!frame]);
  if (!frame) return null;

  const r0 = rem();
  const m = 0.5 * r0; // kept to every viewport edge: the chat button's inset, so the default place lines up with it
  const min = { w: 18 * r0, h: 20 * r0 };
  const { box, vp, btn, bar } = frame;
  // Default place: right edges aligned with the right island, the bottom 8 px above it and the toolbar island, 26 × 36 rem.
  const place = stored ?? { x: 'right', dx: vp.right - btn.right, y: 'bottom', dy: vp.bottom - Math.min(btn.top, bar?.top ?? Infinity) + 8, w: 26 * r0, h: 36 * r0 };
  const r = live ?? placePanel(place, vp, min, m);
  // Placed from the edges its place keeps (a drag from the left and top): opening or closing the sidebar moves the column's
  // left edge but not its right one, so a panel kept at the right stays put in the frame before the next measure.
  const edges = {
    ...(live || place.x === 'left' ? { left: vp.left - box.left + r.left } : { right: box.right - vp.right + vp.width - r.left - r.width }),
    ...(live || place.y === 'top' ? { top: vp.top - box.top + r.top } : { bottom: box.bottom - vp.bottom + vp.height - r.top - r.height }),
  };

  const cornerAt = (e) => {
    if (e.target.closest('button')) return null;
    const b = panelRef.current.getBoundingClientRect();
    const h = e.clientX - b.left < CORNER ? 'w' : b.right - e.clientX < CORNER ? 'e' : '';
    const v = e.clientY - b.top < CORNER ? 'n' : b.bottom - e.clientY < CORNER ? 's' : '';
    return h && v ? v + h : null;
  };
  // Corners resize (capture: before the text box under one); the panel's empty chrome and the header row move it.
  const onPointerDownCapture = (e) => {
    if (e.button || !panelRef.current.contains(e.target)) return; // not a press in a menu portalled out of the panel
    const corner = cornerAt(e);
    const grip = e.target === panelRef.current || (e.target.closest('[data-grip]') && !e.target.closest('button'));
    if (!corner && !grip) return;
    e.preventDefault();
    e.stopPropagation();
    panelRef.current.setPointerCapture(e.pointerId);
    drag.current = { corner, x: e.clientX, y: e.clientY, r, last: null };
  };
  const onPointerMove = (e) => {
    const d = drag.current;
    if (d) return setLive((d.last = dragPanel(d.r, d.corner, e.clientX - d.x, e.clientY - d.y, vp, min, m)));
    const corner = cornerAt(e);
    panelRef.current.style.cursor = corner ? (corner === 'nw' || corner === 'se' ? 'nwse-resize' : 'nesw-resize') : '';
  };
  const onPointerUp = () => {
    const d = drag.current;
    drag.current = null;
    if (d?.last) saveAssistant({ panel: anchorPanel(d.last, vp) }).finally(() => setLive(null)); // a click moves nothing
  };

  // The mic (hold to talk, as push-to-talk, §7h): a live waveform sits in the text box at the caret while it is held (no partial
  // text); on release the box is read-only, the waveform working, until the final text replaces it; it never sends. The focus stays where it is while held (a Space / Enter hold must get its keyup) and goes to the
  // text box at the end.
  const micDown = () => {
    const ed = edRef.current;
    if (!ed || held.current || dictation.current) return;
    held.current = true;
    const d = (dictation.current = dictateInto(ed));
    pttDown((o) => {
      if (dictation.current !== d) return; // a session from before the text box was closed: its box is gone
      setMic(o);
      if (!o.done) return;
      dictation.current = null;
      setLocked(false);
      d.end(joinText(o.committed, o.partial)); // nothing said, an error or a cancel: the waveform goes, nothing is added
    });
  };
  const micUp = () => {
    if (!held.current) return;
    held.current = false;
    pttUp();
    if (dictation.current?.working()) setLocked(true);
    else edRef.current?.view.focus();
  };
  // The Mac (§7h Mac): a click starts macOS Dictation in the text box (it types there), the next one stops it.
  const micToggle = () => {
    if (!macMic) edRef.current?.view.focus();
    toggleDictation();
  };

  // Images pasted or dropped into the box or the panel, or picked with the Attach button, into the tray (MAX_IMAGES a message).
  const addImages = async (files) => {
    const inTray = tray.get().filter((x) => x.kind === 'image').length;
    const room = MAX_IMAGES - inTray;
    if (room <= 0) return;
    const sent = a.messages.reduce((n, x) => n + (x.parts?.filter((p) => p?.kind === 'image').length ?? 0), 0);
    const made = (await Promise.all([...files].slice(0, room).map((f, i) => imageAttachment(f, sent + inTray + 1 + i)))).filter(Boolean);
    if (made.length) tray.set([...tray.get(), ...made]);
    edRef.current?.commands.focus();
  };
  imagesRef.current = addImages;
  const removeAtt = (att) => {
    tray.set(tray.get().filter((x) => x.id !== att.id));
    autoRef.current?.removed(att);
    edRef.current?.commands.focus();
  };
  const submit = () => {
    const ed = edRef.current;
    if (!ed || dictation.current || !send([...tray.get(), ...partsOf(ed.state.doc)])) return;
    stick.current = true;
    autoRef.current?.release();
    tray.set([]);
    ed.commands.clearContent(true);
  };
  const startNewChat = () => { // the tray's attachments go too; the typed text stays
    newChat();
    const ed = edRef.current;
    if (!ed) return;
    autoRef.current?.release();
    tray.set([]);
    const { tr } = ed.state; // pills from before the tray, inline in kept text
    ed.state.doc.descendants((n, pos) => { if (n.type.name === 'pill') tr.delete(tr.mapping.map(pos), tr.mapping.map(pos + 1)); });
    if (tr.docChanged) ed.view.dispatch(tr);
  };
  const cut = a.messages.findLastIndex((x) => x.role === 'divider'); // messages before it are not sent: dimmed
  submitRef.current = submit;
  const badge = MODE_BADGE[assistantMode(conf).permission];
  return (
    <div ref={panelRef} id="assistant-panel" data-assistant-panel role="region" aria-label="Assistant" inert={closing || undefined}
      className="absolute z-[44] flex flex-col rounded-island border bg-island p-1 text-sm shadow-xl"
      style={{ ...edges, width: r.width, height: r.height }}
      onPointerDownCapture={onPointerDownCapture} onPointerMove={onPointerMove} onPointerUp={onPointerUp} onLostPointerCapture={onPointerUp}
      onDragOver={(e) => { if (ready && [...e.dataTransfer.items].some((i) => i.type.startsWith('image/'))) e.preventDefault(); }}
      onDrop={(e) => {
        const files = [...e.dataTransfer.files].filter((f) => f.type.startsWith('image/'));
        if (!ready || !files.length) return;
        e.preventDefault();
        addImages(files);
      }}
      onKeyDown={(e) => e.key === 'Escape' && (e.preventDefault(), e.stopPropagation(), closeChat())}>
      <div data-grip className="flex shrink-0 items-center gap-1.5 py-1 pr-0.5 pl-2 select-none">
        <span className="font-semibold">Assistant</span>
        <StatusDot server={ready ? srv : null} />
        {ready && <ModelMenu edRef={edRef} name={modelName(s)} cli={s.cli} />}
        {badge && (
          <Tip title="Permissions. Change them in Settings." side="top">
            <Badge asChild variant="outline">
              <button type="button" data-permission-badge className="cursor-pointer font-normal text-muted-foreground hover:bg-accent/60 hover:text-accent-foreground"
                onMouseDown={keep} onClick={() => openSettings('assistant')}>{badge}</button>
            </Badge>
          </Tip>
        )}
        <span className="flex-1" />
        {ready && (
          <IconButton label="New chat" tip={{ side: 'top' }} onMouseDown={keep} onClick={startNewChat}><MessageSquarePlus /></IconButton>
        )}
        <ThinkingMenu edRef={edRef} cli={s?.cli} />
        <IconButton label="Close (Esc)" tip={{ side: 'top' }} onMouseDown={keep} onClick={closeChat}><X /></IconButton>
      </div>
      {!s ? (
        <>
          <p className="flex-1 px-2 py-1 text-muted-foreground">Checking...</p>
          <AgentAsk inline />
        </>
      ) : !ready ? (
        <div data-not-installed className="flex flex-1 flex-col items-start gap-2 px-2 py-1">
          <p>{privacy(s?.providerLabel)}</p>
          <p className="text-muted-foreground">{s?.cli ? `${s.providerLabel} ${s.state === 'signed_out' ? 'is not signed in' : 'is not installed'}. ${s.cli.hint}`
            : `Add your ${s?.providerLabel ?? 'Google (Gemini API)'} API key in Settings.`}
            {s?.cli?.state === 'not_found' && s.cli.url && <> <a href={s.cli.url} target="_blank" rel="noreferrer" className="underline">{new URL(s.cli.url).host + new URL(s.cli.url).pathname.replace(/\/$/, '')}</a></>}</p>
          <Button size="sm" onMouseDown={keep} onClick={() => openSettings('assistant')}>Open Settings</Button>
          <span className="flex-1" />
          <AgentAsk inline />
        </div>
      ) : (
        <>
          <div ref={scrollRef} data-chat-messages className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto px-2 py-1"
            onScroll={(e) => { const el = e.currentTarget; stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 16; }}>
            {!a.messages.length && <p className="text-muted-foreground">{privacy(s?.providerLabel)}</p>}
            {a.messages.map((msg, i) => <Message key={msg.id} m={msg} dim={i < cut} />)}
          </div>
          {a.turn && working && (
            <div data-chat-status data-chat-working className="flex shrink-0 items-center gap-1.5 px-2 py-1 text-muted-foreground">
              <Spinner className="size-3.5" /><span className="min-w-0 truncate">Working on "{working}"</span>
            </div>
          )}
          {worker !== null && (
            <div data-chat-status data-chat-background className="flex shrink-0 items-center gap-1.5 px-2 py-1 text-muted-foreground">
              <Bot className="size-3.5 shrink-0" /><span className="min-w-0 flex-1 truncate">Working in the background on "{worker}"</span>
              <Button variant="outline" size="xs" aria-pressed={pane} onMouseDown={keep} onClick={() => setState({ workerPane: !pane })}>{pane ? 'Hide' : 'Show'}</Button>
            </div>
          )}
          {mic?.error && <p data-chat-mic-error className="shrink-0 px-2 py-1 text-xs text-destructive">{mic.error}</p>}
          <AgentAsk inline />
          {atts.length > 0 && (
            <div data-chat-tray className="flex shrink-0 flex-wrap gap-1.5 px-2 pt-1.5">
              {atts.map((t) => (
                <div key={t.id} data-tray-item={t.kind} className="relative">
                  {t.thumb
                    ? <img src={t.thumb} alt={t.label} title={t.label} className="h-12 max-w-24 rounded-md border object-cover" />
                    : <span className={cn(PILL_CLASS, 'mx-0 pr-5 leading-6')} title={t.label}>{t.label}</span>}
                  <button type="button" aria-label={`Remove ${t.label}`} onMouseDown={keep} onClick={() => removeAtt(t)}
                    className={cn('absolute flex size-4 items-center justify-center rounded-full',
                      t.thumb ? '-top-1.5 -right-1.5 bg-foreground/80 text-background hover:bg-foreground'
                        : 'top-1 right-0.5 text-muted-foreground hover:bg-accent/60 hover:text-accent-foreground')}>
                    <X className="size-3" />
                  </button>
                </div>
              ))}
            </div>
          )}
          <form className="flex shrink-0 items-end gap-1 p-1" onSubmit={(e) => { e.preventDefault(); submit(); }}>
            <IconButton size="regular" label={MAC ? 'Dictate into the message' : 'Hold to dictate into the message'} tip={{ side: 'top' }} pressed={MAC ? macMic : !!mic?.recording}
              disabled={locked} onPointerEnter={warmDictation} {...(MAC ? { onMouseDown: keep, onClick: micToggle } : hold(micDown, micUp))}
              className={cn((MAC ? macMic : mic?.recording) && 'bg-destructive/20 text-destructive hover:bg-destructive/25 hover:text-destructive')}>
              <Mic />
            </IconButton>
            <IconButton size="regular" label="Attach an image" tip={{ side: 'top' }} disabled={locked} onMouseDown={keep}
              onClick={() => fileRef.current?.click()}>
              <ImagePlus />
            </IconButton>
            <input ref={fileRef} type="file" accept="image/*" multiple hidden onChange={(e) => { addImages(e.target.files); e.target.value = ''; }} />
            <div className="relative min-w-0 flex-1">
              <div ref={boxRef} />
              {blank && <span aria-hidden className="pointer-events-none absolute top-1.5 left-[calc(0.5rem+1px)] text-sm text-muted-foreground">Message the assistant</span>}
            </div>
            {!s?.cli && <ContextRing usage={a.usage} window={s?.ctx} />}
            {a.turn ? (
              <IconButton size="regular" variant="secondary" label="Stop" tip={{ side: 'top' }} onMouseDown={keep} onClick={stop}><Square className="fill-current" /></IconButton>
            ) : (
              <IconButton size="regular" variant="default" type="submit" label="Send (Enter)" tip={{ side: 'top' }}
                disabled={(empty && !atts.length) || locked || !!mic?.recording} onMouseDown={keep}><ArrowUp /></IconButton>
            )}
          </form>
        </>
      )}
    </div>
  );
}

export function Assistant() {
  const islandRef = useRef(null);
  const open = useAssistant().open;
  const pane = useStore((s) => s.workerPane && !!s.worker); // the background window's live view (§7i Background window)
  const off = useStore((s) => (s.settings?.assistant?.provider ?? ASSISTANT_DEFAULTS.provider) === 'none'); // Settings > Assistant > Provider > None (the default)
  const [shown, setShown] = useState(open); // the panel stays mounted while it plays its close sequence
  if (open && !shown) setShown(true);
  const ready = usable(useAssistant().status);
  const conf = useStore((s) => s.settings?.assistant);
  useEffect(() => { if (!WORKER) refreshStatus(); }, [conf]); // whether the chat button shows
  useEffect(() => { // and again on coming back to the window (a Claude Code or Codex installed meanwhile)
    if (WORKER) return undefined;
    const f = () => refreshStatus();
    addEventListener('focus', f);
    return () => removeEventListener('focus', f);
  }, []);
  useEffect(() => {
    const onKey = (e) => {
      // §7k; in a Document's text Ctrl+Shift+A is Word's All caps (docs/plans/word/plan.md §1.13)
      if (!keyIs('app.assistant', e) || wordKeyWins(e)) return;
      const st = getState();
      if (st.dialog || st.confirm || setupOpen(st) || (st.settings?.assistant?.provider ?? ASSISTANT_DEFAULTS.provider) === 'none') return;
      e.preventDefault();
      e.stopPropagation();
      if (!e.repeat) toggleChat();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, []);
  return (
    <>
      <RightIsland islandRef={islandRef} chat={!off && ready} />
      {!off && shown && <ChatPanel islandRef={islandRef} closing={!open} onClosed={() => setShown(false)} />}
      {pane && <BackgroundPane />}
    </>
  );
}
