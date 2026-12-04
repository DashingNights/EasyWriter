import { useEffect, useState, useSyncExternalStore } from 'react';
import { cn } from 'cn';
import { Pause, Play, Settings, SkipBack, SkipForward, X } from 'lucide-react';
import { keepFocus } from '../../../app/components/board/controls.jsx';
import { Tip } from '../../../app/components/Tip.jsx';
import { HIT, ISLAND, SMALL_ISLAND } from '../../../tooling/ribbon/place.mjs';
import { configure, onRead, RATES, readState, step, stop, toggle } from './readaloud.js';

const speech = () => globalThis.__wordTest?.speech ?? globalThis.speechSynthesis ?? null;

function PlayerButton({ tip, dataAttr, side = 'bottom', on = false, onClick, children }) {
  return (
    <Tip title={tip} side={side}>
      <button type="button" aria-label={tip} aria-pressed={on || undefined} data-read-aloud={dataAttr}
        onMouseDown={keepFocus} onClick={onClick}
        className={cn('inline-flex size-7 items-center justify-center rounded-sm text-foreground outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring',
          on && 'bg-accent')}>
        {children}
      </button>
    </Tip>
  );
}

/** Floating ribbon-row Read Aloud player island while Read Aloud is active. */
export function ReadAloudIsland({ popupSide = 'bottom' }) {
  const st = useSyncExternalStore(onRead, readState);
  const [open, setOpen] = useState(false);
  const [voices, setVoices] = useState([]);

  useEffect(() => {
    if (!st.active) setOpen(false);
  }, [st.active]);

  useEffect(() => {
    if (!open) return undefined;
    const load = () => setVoices(speech()?.getVoices?.() ?? []);
    load();
    const S = speech();
    S?.addEventListener?.('voiceschanged', load);
    return () => S?.removeEventListener?.('voiceschanged', load);
  }, [open]);

  if (!st.active) return null;
  const shownSpeed = `${Number(st.rate).toFixed(1)}x`;

  return (
    <div className="relative pointer-events-auto">
      <div data-read-aloud="" data-read-aloud-bar="" data-paused={st.paused || undefined} role="toolbar" aria-label="Read Aloud"
        className={cn(ISLAND, SMALL_ISLAND, HIT)}>
        <PlayerButton tip="Previous paragraph" dataAttr="prev" side={popupSide} onClick={() => step(-1)}>
          <SkipBack className="size-4" />
        </PlayerButton>
        <PlayerButton tip={st.paused ? 'Play' : 'Pause'} dataAttr="play" side={popupSide} on={!st.paused} onClick={toggle}>
          {st.paused ? <Play className="size-4" /> : <Pause className="size-4" />}
        </PlayerButton>
        <PlayerButton tip="Next paragraph" dataAttr="next" side={popupSide} onClick={() => step(1)}>
          <SkipForward className="size-4" />
        </PlayerButton>
        <span className="mx-0.5 h-6 w-px bg-border" />
        <PlayerButton tip="Read Aloud settings" dataAttr="settings" side={popupSide} on={open} onClick={() => setOpen((o) => !o)}>
          <Settings className="size-4" />
        </PlayerButton>
        <span className="mx-0.5 h-6 w-px bg-border" />
        <PlayerButton tip="Stop reading" dataAttr="close" side={popupSide} onClick={stop}>
          <X className="size-4" />
        </PlayerButton>
      </div>
      {open && (
        <div data-read-aloud-settings=""
          className={cn('absolute right-0 z-30 flex w-64 flex-col gap-2 rounded-island border bg-popover p-3 text-xs text-popover-foreground shadow-lg',
            popupSide === 'top' ? 'bottom-full mb-1' : 'top-full mt-1')}>
          <label className="flex items-center gap-2">
            <span className="w-16 shrink-0">Speed</span>
            <input type="range" aria-label="Reading speed" min={RATES.min} max={RATES.max} step={RATES.step} value={st.rate}
              className="flex-1 accent-primary" onChange={(e) => configure({ rate: Number(e.target.value) })} />
            <span className="w-9 text-right tabular-nums">{shownSpeed}</span>
          </label>
          <label className="flex items-center gap-2">
            <span className="w-16 shrink-0">Voice</span>
            <select aria-label="Voice" value={st.voice ?? ''} onChange={(e) => configure({ voice: e.target.value || null })}
              className="h-6 min-w-0 flex-1 rounded-md border border-input bg-background px-1">
              <option value="">Automatic</option>
              {voices.map((v) => <option key={v.voiceURI ?? v.name} value={v.name}>{v.name}</option>)}
            </select>
          </label>
        </div>
      )}
    </div>
  );
}
