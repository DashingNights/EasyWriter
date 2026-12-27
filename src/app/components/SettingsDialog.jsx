import { startTransition, useCallback, useEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { toast } from 'sonner';
import { ArrowDown, ArrowUp, Bot, Check, ChevronDown, CloudUpload, ExternalLink, Globe, Keyboard, MessageSquare, Mic, Monitor, Moon, Plus, Puzzle, SlidersHorizontal, Sparkles, Sun, Tags, Trash2, Type, X } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from '@/components/ui/command';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';
import { Slider } from '@/components/ui/slider';
import { Switch } from '@/components/ui/switch';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { FONT_SIZES, TEXT_COLORS, HIGHLIGHTS, FONTS } from '../../extensions.js';
import { keyLabel, withKey } from '../keybinds.js';
import { motion, MOTION } from '../motion.js';
import { applyPalette, changeSettings, confirmDialog, PALETTE, runSetup, saveSettings } from '../actions.js';
import { ASSISTANT_DEFAULTS, cliEfforts, saveAssistant } from '../assistant/assistant.js';
import { normalizeAssistant, patchAssistant, switchProvider } from '../../assistant/profiles.js';
import { PROVIDER_SEARCH } from '../../assistant/search.js';
import QWEN_MODELS from '../../assistant/qwen-models.json';
import { ADVANCED, NUMBERS } from '../../assistant/advanced.js';
import { DICTATION_DEFAULTS, englishName, findLanguages, languageName, REGIONS, spoken, spokenFields } from '../dictation/core.mjs';
import { LanguageNotice, mb, ModelFiles } from '../dictation/Dictation.jsx';
import { openInstall } from '../dictation/dictation.js';
import { defaultTag, draftsWithTag, projectItems, pruneMap, tagList } from '../drafts-meta.js';
import { DEFAULT_PAGE_WIDTH } from '../../formats.mjs';
import { MAC } from '../../platform.mjs';
import { INTEGRATIONS } from '../../integrations/index.mjs';
import { copy, GitHubCode, IntegrationRows, ipcMessage, RepoPicker, useGitHubStatus, useRepos } from '../setup/shared.jsx';
import { GitHubMark } from './brands.jsx';
import { settingsSections } from '../../integrations/ui.js';
import { columnsFollowing } from '../plans.js';
import { getState, useStore } from '../store.js';
import { DEFS, effective, keybindsKey, overridesOf } from '../keys.mjs';
import { ColorSwatch } from '../../tooling/kit/ColorPicker.jsx';
import { FormDialog } from './FormDialog.jsx';
import { KeybindsSection } from './KeybindsSection.jsx';
import { startTutorial } from './Tutorial.jsx';
import { Help, IconButton } from './Tip.jsx';

const NONE = '-'; // Radix Select items need a non-empty value: stands for '' (default font, no highlight)
const BLANK = { name: '', fontFamily: '', size: 100, color: 'root', highlight: '', bold: false, italic: false, underline: false };
let rowKey = 0;

// Like the old native selects: a stored value that is not an option falls back to the first option.
const fontValue = (v) => (FONTS.some((f) => f.css === v) ? v : '');
const sizeValue = (v) => String(FONT_SIZES.includes(Number(v)) ? Number(v) : FONT_SIZES[0]);

// The window zoom levels (settings.uiScale, main.js zoomLevel): Chromium's, 1.2 ** level of 100 %, in steps of 0.5.
const UI_SCALES = Array.from({ length: 17 }, (_, i) => -3 + i / 2).map((l) => [String(l), `${Math.round(1.2 ** l * 100)}%`]);

/** UI scale: applied and saved at once, as Ctrl+= / Ctrl+- / Ctrl+0 do (main.js window.zoom), so it shows their changes too.
 * Cancel puts it back (AT_ONCE), theirs too. */
function UiScale() {
  const value = useStore((s) => String(s.settings?.uiScale ?? 0));
  return <>
    <Label className="text-muted-foreground">UI scale</Label>
    <div className="flex items-center gap-2">
      <Pick label="UI scale" value={value} onChange={(v) => saveSettings({ uiScale: Number(v) })} options={UI_SCALES} className="w-24" />
      <span className="text-xs text-muted-foreground">{keyLabel('app.zoomIn')} and {keyLabel('app.zoomOut')} change it too</span>
    </div>
  </>;
}

// The app's colours (settings.uiTheme), applied at once like the UI scale.
const UI_THEMES = [['light', 'Light', Sun, 'Light'], ['system', 'Auto', Monitor, 'Follows the system'], ['dark', 'Dark', Moon, 'Dark']];

function UiTheme() {
  const value = useStore((s) => s.settings?.uiTheme ?? 'system');
  return <>
    <Label className="text-muted-foreground">Theme</Label>
    <ToggleGroup type="single" variant="outline" size="sm" aria-label="Theme" value={value} onValueChange={(v) => v && changeSettings({ uiTheme: v })}>
      {UI_THEMES.map(([v, label, Icon, title]) => <ToggleGroupItem key={v} value={v} title={title}><Icon />{label}</ToggleGroupItem>)}
    </ToggleGroup>
  </>;
}

// The palette of the theme in effect (settings.palette, actions.js PALETTE), in the app's colour picker (§6c, opaque): a colour
// shows while it is picked and is saved when its picker closes; only the colours changed are kept, so the others follow the
// theme. Reset drops the theme's. Cancel puts the palette back as Settings found it (AT_ONCE).
const readPalette = () => {
  const css = getComputedStyle(document.documentElement);
  return Object.fromEntries(PALETTE.map(([key]) => [key, css.getPropertyValue(`--${key}`).trim()]));
};

function UiPalette() {
  const theme = useStore((s) => (s.uiDark ? 'dark' : 'light'));
  const changed = useStore((s) => !!s.settings?.palette?.[theme]);
  const [values, setValues] = useState(readPalette);
  const latest = useRef(null); // the last one saved: the store has it only once its save is back
  useEffect(() => setValues(readPalette()), [theme]);
  const current = () => latest.current ?? getState().settings.palette ?? {};
  const pick = (key, value) => {
    const all = current();
    return { ...all, [theme]: { ...all[theme], [key]: value } };
  };
  const save = (palette) => {
    applyPalette(palette); // shown before its save is back, so the swatches read it
    latest.current = palette;
    setValues(readPalette());
    saveSettings({ palette });
  };
  const reset = () => {
    const { [theme]: _, ...rest } = current();
    save(rest);
  };
  return <>
    <Label className="text-muted-foreground">{theme === 'dark' ? 'Dark palette' : 'Light palette'}</Label>
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
      {PALETTE.map(([key, label, title]) => (
        <label key={key} className="flex cursor-pointer items-center gap-1.5 text-xs" data-palette={key}>
          <ColorSwatch title={title} label={label} value={values[key]} alpha={false}
            onPreview={(v) => applyPalette(pick(key, v))} onChange={(v) => save(pick(key, v))} />
          {label}
        </label>
      ))}
      <Button type="button" variant="outline" size="sm" disabled={!changed} onClick={reset}>Reset</Button>
    </div>
  </>;
}

// Settings > Motion (settings.reduceMotion and settings.motion, motion.js), applied at once like the theme. Custom lists every
// animation, each one playing until its switch is turned off.
const REDUCE_MOTION = [['off', 'Off', 'Every animation plays'], ['system', 'Auto', 'Follows the system'], ['on', 'On', 'No animation plays'],
  ['custom', 'Custom', 'Choose which ones play']];

function MotionSection() {
  const mode = useStore((s) => s.settings?.reduceMotion ?? 'system');
  const off = useStore((s) => s.settings?.motion ?? {});
  const latest = useRef(null); // the last map asked for: the store has it only once its save is back
  const play = (name, on) => {
    const { [name]: _, ...rest } = latest.current ?? off;
    latest.current = on ? rest : { ...rest, [name]: false };
    changeSettings({ motion: latest.current });
  };
  return <>
    <div className={FIELDS}>
      <Label className="text-muted-foreground">Reduce motion</Label>
      <ToggleGroup type="single" variant="outline" size="sm" aria-label="Reduce motion" value={mode} onValueChange={(v) => v && changeSettings({ reduceMotion: v })}>
        {REDUCE_MOTION.map(([v, label, title]) => <ToggleGroupItem key={v} value={v} title={title}>{label}</ToggleGroupItem>)}
      </ToggleGroup>
    </div>
    {mode === 'custom' && <div className="grid gap-3" data-motion-list>
      {MOTION.map(([name, , label, hint]) => (
        <div key={name} className="flex items-start gap-2">
          <Switch id={`set-motion-${name}`} className="mt-0.5" checked={off[name] !== false} onCheckedChange={(on) => play(name, on)} />
          <div className="grid gap-0.5">
            <Label htmlFor={`set-motion-${name}`}>{label}</Label>
            <span className="text-xs text-muted-foreground">{hint}</span>
          </div>
        </div>
      ))}
    </div>}
  </>;
}

export function Pick({ value, onChange, options, className = 'w-36', label }) {
  return (
    <Select value={value === '' ? NONE : value} onValueChange={(v) => onChange(v === NONE ? '' : v)}>
      <SelectTrigger size="sm" aria-label={label} className={className}><SelectValue /></SelectTrigger>
      <SelectContent>
        {options.map(([v, text]) => <SelectItem key={v} value={v === '' ? NONE : String(v)}>{text}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}

const fontOptions = (none) => [['', none], ...FONTS.map((f) => [f.css, f.label])];
const sizeOptions = FONT_SIZES.map((n) => [n, `${n}%`]);
const colorOptions = Object.entries(TEXT_COLORS);
const highlightOptions = [['', 'None'], ...HIGHLIGHTS.map((k) => [k, TEXT_COLORS[k] || k])];

function presetRow(p) {
  return {
    key: ++rowKey,
    id: p.id,
    name: p.name || '',
    fontFamily: fontValue(p.fontFamily),
    size: sizeValue(p.size),
    color: (p.color || 'root') in TEXT_COLORS ? p.color || 'root' : 'root',
    highlight: HIGHLIGHTS.includes(p.highlight) ? p.highlight : '',
    bold: !!p.bold,
    italic: !!p.italic,
    underline: !!p.underline,
  };
}

const readRow = (r, i) => ({
  id: r.id || `p${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`,
  name: r.name.trim() || `Preset ${i + 1}`,
  fontFamily: r.fontFamily,
  size: Number(r.size),
  color: r.color,
  highlight: r.highlight,
  bold: r.bold,
  italic: r.italic,
  underline: r.underline,
});

const tagRow = (t) => ({ key: ++rowKey, id: t.id, name: t.name, color: t.color });
const readTag = (r, i) => ({ id: r.id, name: r.name.trim() || `Tag ${i + 1}`, color: r.color });
const URL_RE = /^https?:\/\/\S+$/;
export const pathValue = (v) => v.trim().replace(/^"(.*)"$/, '$1'); // "Copy as path" quotes it
const FIELDS = 'grid grid-cols-[8rem_auto] items-center justify-start gap-x-3 gap-y-2'; // label column | control

/** The languages the user speaks (core.mjs spoken): each with Remove, then Add a language. None shows as Automatic. */
export function SpokenLanguages({ value: list, onChange }) {
  return (
    <div className="flex flex-wrap items-center gap-1.5" data-dictation-languages>
      {list.length ? list.map((code) => (
        <Button key={code} type="button" variant="outline" size="sm" className="h-7 gap-1 px-2" aria-label={`Remove ${languageName(code)}`}
          data-language={code} onClick={() => onChange(list.filter((c) => c !== code))}>{languageName(code)}<X /></Button>
      )) : <span className="text-muted-foreground">Automatic (any language)</span>}
      <AddLanguage list={list} onChange={onChange} />
    </div>
  );
}

/** Add a language: every language whisper knows, grouped by where it is spoken (core.mjs REGIONS), each in its own name with
 * its English one, and the regions in a column beside the list: a click jumps to one, and the one at the top of the list is
 * marked. Typing searches any of its names (Cantonese finds 粵語) as one list. A click adds or removes one and closes the list,
 * its search cleared. Modal, so the setup's or Settings' dialog leaves the wheel to the list (it blocks scrolling outside it). */
function AddLanguage({ list, onChange }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [at, setAt] = useState(REGIONS[0][0]); // the region at the top of the list
  const listRef = useRef(null);
  const searching = !!query.trim();
  const groups = searching ? [['', findLanguages(query)]] : REGIONS;
  const close = () => {
    setOpen(false);
    setQuery(''); // the next language is searched from scratch
    setAt(REGIONS[0][0]);
  };
  const toggle = (code) => {
    onChange(list.includes(code) ? list.filter((c) => c !== code) : [...list, code]);
    close(); // the next one is the user's own click on Add a language (the user, 2026-10-26)
  };
  const top = (region) => listRef.current?.querySelector(`[data-language-region="${region}"]`)?.offsetTop ?? Infinity;
  const jump = (region) => {
    listRef.current.scrollTop = top(region);
    setAt(region);
  };
  const follow = () => {
    const el = listRef.current;
    const last = el.scrollTop + el.clientHeight >= el.scrollHeight - 2; // a short last region never reaches the top
    setAt(last ? REGIONS.at(-1)[0] : REGIONS.map(([r]) => r).findLast((r) => top(r) <= el.scrollTop + 8) ?? REGIONS[0][0]);
  };
  return (
    <Popover modal open={open} onOpenChange={(o) => (o ? setOpen(true) : close())}>
      <PopoverTrigger asChild>
        <Button type="button" variant="outline" size="sm" className="h-7 px-2" aria-label="Add a language"><Globe />Add a language<ChevronDown className="opacity-50" /></Button>
      </PopoverTrigger>
      <PopoverContent align="start" className="w-[26rem] p-0">
        <Command shouldFilter={false} className="bg-transparent">
          <CommandInput placeholder="Search, for example Cantonese" value={query} onValueChange={setQuery} />
          <div className="flex">
            {!searching && (
              <nav aria-label="Regions" className="grid w-28 shrink-0 content-start gap-0.5 border-r p-1" data-language-regions>
                {REGIONS.map(([region]) => (
                  <button key={region} type="button" onClick={() => jump(region)} aria-current={at === region || undefined} data-region={region}
                    className="rounded-sm px-2 py-1.5 text-left text-sm text-muted-foreground outline-none hover:bg-accent/60 hover:text-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50 aria-[current]:bg-accent/60 aria-[current]:text-foreground">
                    {region}
                  </button>
                ))}
              </nav>
            )}
            <CommandList ref={listRef} onScroll={searching ? undefined : follow} className="relative max-h-72 min-w-0 flex-1">
              <CommandEmpty>No language found.</CommandEmpty>
              {groups.map(([region, langs]) => (
                <CommandGroup key={region} heading={region || undefined} data-language-region={region || undefined}>
                  {langs.map(([code, name]) => (
                    <CommandItem key={code} value={`${region}:${code}`} data-language-option={code} onSelect={() => toggle(code)}>
                      <Check className={list.includes(code) ? '' : 'invisible'} />
                      <span className="truncate">{name}</span>
                      {englishName(code) !== name && <span className="ml-auto truncate text-xs text-muted-foreground">{englishName(code)}</span>}
                    </CommandItem>
                  ))}
                </CommandGroup>
              ))}
            </CommandList>
          </div>
        </Command>
      </PopoverContent>
    </Popover>
  );
}

/** Settings > Dictation on the Mac (SPEC §7h Mac): macOS Dictation in place of the Whisper controls. */
function MacDictation() {
  return (
    <div className="flex items-center gap-1" data-dictation-mac>
      macOS Dictation types where the cursor is. Turn it on in System Settings &gt; Keyboard &gt; Dictation.
      <Help>
        Add English and Cantonese (Hong Kong) there under Languages. Press the Globe key twice to start it, or use the mic
        button or {withKey('Hold to dictate', 'app.dictate')}.
      </Help>
    </div>
  );
}

/** Settings > Dictation (SPEC §7h): status and install, model, the downloaded models, language, microphone; under Advanced,
 * an existing whisper.cpp in place of the downloads. `value` is the dialog's copy of settings.dictation. */
function DictationSection({ value: d, onChange }) {
  const edit = (patch) => onChange((v) => ({ ...v, ...patch }));
  const [status, setStatus] = useState(null);
  const [mics, setMics] = useState([]);
  const [checked, setChecked] = useState(0); // bumped after an install or a deleted model: status and models again
  useEffect(() => {
    let live = true;
    const over = { model: d.model, serverPath: pathValue(d.serverPath), modelPath: pathValue(d.modelPath), serverUrl: d.serverUrl.trim() };
    window.api.dictation.status(over).then((st) => live && setStatus(st), () => live && setStatus(null));
    return () => { live = false; };
  }, [d.model, d.serverPath, d.modelPath, d.serverUrl, checked]);
  useEffect(() => {
    navigator.mediaDevices.enumerateDevices()
      .then((list) => setMics(list.filter((m) => m.kind === 'audioinput' && !['default', 'communications'].includes(m.deviceId))), () => {});
  }, []);
  const install = async () => {
    const done = await openInstall({ model: d.model, language: d.language });
    if (done) edit(done);
    setChecked((n) => n + 1);
  };
  const models = status?.models.map((m) => [m.id, `${m.label} (${mb(m.bytes)})${m.downloaded ? '' : ', not downloaded'}`]) ?? [[d.model, d.model]];
  return (
    <div className={FIELDS}>
      <Label className="text-muted-foreground">Status</Label>
      <div className="flex items-center gap-2" data-dictation-status>
        {!status ? 'Checking...' : status.url ? `Using the server at ${status.url}` : status.ready ? 'Installed' : `Not installed: ${status.missing.map((m) => m.label).join(', ')}`}
        {status && !status.ready && <Button type="button" variant="outline" size="sm" onClick={install}>Install...</Button>}
      </div>
      <Label className="text-muted-foreground">Model</Label>
      <Pick label="Dictation model" value={d.model} onChange={(model) => edit({ model })} options={models} className="w-72" />
      <Label className="self-start pt-0.5 text-muted-foreground">Downloaded</Label>
      <ModelFiles selected={d.model} version={checked} onChange={(patch) => { if (patch) edit(patch); setChecked((n) => n + 1); }} />
      <Label className="self-start pt-1.5 text-muted-foreground">Languages</Label>
      <div className="grid max-w-md gap-1.5">
        <SpokenLanguages value={spoken(d)} onChange={(list) => edit(spokenFields(list))} />
        <span className="text-xs text-muted-foreground">
          With one language, dictation always uses it. With more, it picks the likeliest of them each time.
        </span>
        {!d.modelPath.trim() && !d.serverUrl.trim() &&
          <LanguageNotice model={d.model} list={spoken(d)} models={status?.models ?? []} onSwitch={(model) => edit({ model })} />}
      </div>
      <Label className="text-muted-foreground">Microphone</Label>
      <Pick label="Microphone" value={mics.some((m) => m.deviceId === d.micId) ? d.micId : ''} onChange={(micId) => edit({ micId })} className="w-72"
        options={[['', 'System default'], ...mics.map((m, i) => [m.deviceId, m.label || `Microphone ${i + 1}`])]} />
      <details className="col-span-2" data-agent-deny>
        <summary className="cursor-pointer text-muted-foreground">Use an existing whisper.cpp (advanced)</summary>
        <div className={`mt-2 ${FIELDS}`}>
          <Label htmlFor="set-dict-exe" className="text-muted-foreground">Server program</Label>
          <Input id="set-dict-exe" className="h-8 w-96" placeholder="C:\...\whisper-server.exe" value={d.serverPath} onChange={(e) => edit({ serverPath: e.target.value })} />
          <Label htmlFor="set-dict-model" className="text-muted-foreground">Model file</Label>
          <Input id="set-dict-model" className="h-8 w-96" placeholder="C:\...\ggml-....bin" value={d.modelPath} onChange={(e) => edit({ modelPath: e.target.value })} />
          <Label htmlFor="set-dict-url" className="text-muted-foreground">Server URL</Label>
          <Input id="set-dict-url" className="h-8 w-96" placeholder="http://127.0.0.1:8080" value={d.serverUrl} onChange={(e) => edit({ serverUrl: e.target.value })} />
          <span />
          <span className="text-xs text-muted-foreground">The program and model file replace the downloads. With a server URL, nothing is started.</span>
        </div>
      </details>
    </div>
  );
}

// settings.assistant.permission (the executor's policy for the assistant, SPEC §8 Policy) and its line under the select.
export const PERMISSIONS = [['standard', 'Standard'], ['ask', 'Ask first'], ['readonly', 'Read only'], ['all', 'Allow all']];
// settings.assistant.provider (2026-10-08); 'none' turns the assistant off (no chat button, no shortcut).
export const PROVIDERS = [['none', 'None'], ['codex', 'ChatGPT (Codex)'], ['claude', 'Claude (Claude Code)'], ['agy', 'Google AI (Antigravity)'], ['deepseek', 'DeepSeek'], ['google', 'Google (Gemini API)'], ['qwen', 'Qwen Cloud']];
// Claude Code, Codex, and Antigravity (SPEC §7i Coding CLIs): the user's installed CLI with its own sign-in; its path, model and effort fields.
export const CLI = {
  claude: { path: 'claudePath', model: 'claudeModel', effort: 'claudeEffort', label: 'Claude (Claude Code)' },
  codex: { path: 'codexPath', model: 'codexModel', effort: 'codexEffort', label: 'ChatGPT (Codex)' },
  agy: { path: 'agyPath', model: 'agyModel', effort: 'agyEffort', label: 'Google AI (Antigravity)' },
};
const OTHER = 'other'; // the model menu's "Another model" entry
const cap = (s) => s.charAt(0).toUpperCase() + s.slice(1);

/** The setup of Claude Code or Codex: where it is and its version, its sign-in, Test (one short turn that calls ui_state), the model
 * (Default, the CLI's models, or an id) and the effort. `status` is assistant.status for the dialog's fields. */
function CliSetup({ value: a, edit, status, recheck }) {
  const f = CLI[a.provider];
  const c = status?.cli;
  const models = c?.models ?? [];
  const [other, setOther] = useState(false); // "Another model" picked: the id field shows
  const own = a[f.model].trim() && !models.some(([id]) => id === a[f.model].trim()) ? [[a[f.model], a[f.model]]] : []; // an id typed before
  const [test, setTest] = useState(null);
  useEffect(() => {
    setTest(null);
    setOther(false);
  }, [a.provider]);
  const model = other ? OTHER : a[f.model];
  const agyOrchestrator = a.provider === 'agy' && /orchestrator/i.test(a[f.model] || '');
  const efforts = cliEfforts(c, a[f.model]);
  const fixedEffort = !!a[f.model] && !!c?.modelEfforts && Object.hasOwn(c.modelEfforts, a[f.model]) && efforts.length === 0;
  const pickCliModel = (v) => {
    setOther(v === OTHER);
    if (v === OTHER) return;
    const nextEfforts = cliEfforts(c, v);
    const keepEffort = !a[f.effort] || nextEfforts.includes(a[f.effort]);
    edit({ [f.model]: v, ...(keepEffort ? {} : { [f.effort]: '' }) });
  };
  const runTest = () => {
    setTest({ running: true });
    window.api.assistant.cliTest({ provider: a.provider, [f.path]: pathValue(a[f.path]), [f.model]: a[f.model].trim(), [f.effort]: a[f.effort] })
      .then(setTest, (e) => setTest({ ok: false, message: e.message }));
  };
  const testLine = !test ? '' : test.running ? 'Testing...'
    : test.ok && test.tools ? `Works. EasyWriter's tools answered and ${f.label} replied "${test.reply}".`
      : test.ok ? `${f.label} replied but did not reach EasyWriter's tools.` : test.message || 'The test failed.';
  return (
    <div className="grid gap-1.5" data-assistant-cli>
      <div className="flex items-center gap-2">
        <Label htmlFor="set-asst-cli-path" className="w-16 text-muted-foreground">Program</Label>
        <Input id="set-asst-cli-path" className="h-8 w-[28rem]" spellCheck={false} placeholder={c?.path ?? `Found on PATH`}
          value={a[f.path]} onChange={(e) => edit({ [f.path]: e.target.value })} />
        <Help>
          {f.label} runs on your computer with its own sign-in. It gets EasyWriter's tools and none of its own, and your messages
          and drafts go to its provider.
        </Help>
      </div>
      <span className="max-w-[36rem] text-xs text-muted-foreground" data-cli-found>
        {!c ? 'Looking for it...' : c.state === 'not_found' ? (
          <>{c.hint}{c.url && <> <a href={c.url} target="_blank" rel="noreferrer" className="underline">{new URL(c.url).host + new URL(c.url).pathname.replace(/\/$/, '')}</a></>}</>
        ) : `${c.version} at ${c.path}`}
      </span>
      {c && c.state !== 'not_found' && (
        <div className="flex items-center gap-2" data-cli-signin>
          <span className="text-sm">{c.signedIn ? `Signed in${c.account ? ` (${c.account})` : ''}` : `Not signed in. ${c.hint}`}</span>
          <Button type="button" size="sm" variant="outline" onClick={recheck}>Check again</Button>
        </div>
      )}
      <div className="flex items-center gap-2">
        <Label className="w-16 text-muted-foreground">Model</Label>
        <Pick label={`${f.label} model`} value={model} className="w-48"
          onChange={pickCliModel}
          options={[['', 'Default'], ...models, ...own, [OTHER, 'Another model']]} />
        {other && <Input aria-label="Model id" className="h-8 w-60" spellCheck={false} placeholder="Model id" value={a[f.model]} onChange={(e) => edit({ [f.model]: e.target.value })} />}
      </div>
      {agyOrchestrator && <span className="text-xs text-destructive">Orchestrator models are disabled in EasyWriter. Pick another model.</span>}
      <div className="flex items-center gap-2">
        <Label className="w-16 text-muted-foreground">Effort</Label>
        <Pick label={`${f.label} effort`} value={fixedEffort ? '' : a[f.effort]} className="w-48" onChange={(v) => edit({ [f.effort]: v })}
          options={fixedEffort ? [['', 'Fixed by model']] : [['', 'Default'], ...efforts.map((e) => [e, cap(e)])]} />
      </div>
      <div className="flex items-center gap-2" data-cli-test>
        <Button type="button" size="sm" variant="outline" disabled={c?.state !== 'ready' || test?.running} onClick={runTest}>Test</Button>
        {testLine ? <span className="text-xs text-muted-foreground">{testLine}</span> : <Help>Runs one short turn on your plan.</Help>}
      </div>
    </div>
  );
}
// Each provider's key and model fields, where its key comes from, its name. Qwen Cloud's model is picked in the chat panel.
export const PROVIDER = {
  qwen: { key: 'qwenKey', model: 'qwenModel', from: 'From home.qwencloud.com', label: 'Qwen Cloud' },
  google: { key: 'googleKey', model: 'googleModel', from: 'From aistudio.google.com', model0: 'gemini-3.8-flash', label: 'Google (Gemini API)' },
  deepseek: { key: 'deepseekKey', model: 'deepseekModel', from: 'From platform.deepseek.com', model0: 'deepseek-flash', label: 'DeepSeek' },
};
export const providerOf = (a) => (a.provider === 'none' || Object.hasOwn(PROVIDER, a.provider) || Object.hasOwn(CLI, a.provider) ? a.provider : 'qwen');

/** Qwen Cloud's models for the chat panel's model menu (settings.assistant.qwenModels): the known ones, then any added by id. */
function QwenModels({ value: a, edit }) {
  const [id, setId] = useState('');
  const on = a.qwenModels ?? [];
  const all = [...QWEN_MODELS, ...on.filter((m) => !QWEN_MODELS.some((k) => k.id === m)).map((m) => ({ id: m, label: m }))];
  const toggle = (m, v) => edit({ qwenModels: v ? [...on, m] : on.filter((x) => x !== m) });
  const add = () => {
    const m = id.trim();
    if (m && !on.includes(m)) edit({ qwenModels: [...on, m] });
    setId('');
  };
  return (
    <div className="grid gap-1.5" data-qwen-models>
      <span className="text-xs text-muted-foreground">Models to show in the chat panel</span>
      <div className="grid w-[36rem] grid-cols-2 gap-x-4 gap-y-1">
        {all.map((m) => (
          <label key={m.id} className="flex items-center gap-2">
            <Checkbox checked={on.includes(m.id)} onCheckedChange={(v) => toggle(m.id, v === true)} />
            <span>{m.label}</span>
          </label>
        ))}
      </div>
      <div className="flex items-center gap-2">
        <Input aria-label="Model id" className="h-8 w-60" spellCheck={false} placeholder="Another model id" value={id}
          onChange={(e) => setId(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && (e.preventDefault(), add())} />
        <Button type="button" size="sm" variant="ghost" disabled={!id.trim()} onClick={add}><Plus />Add</Button>
      </div>
    </div>
  );
}
// The Advanced numbers (src/assistant/advanced.js): label and unit.
const ADVANCED_FIELDS = [
  ['maxResult', 'Tool answer size', 'characters'], ['shots', 'Screenshots kept', 'with their picture'],
  ['cloudKeep', 'Results kept', 'tool answers sent in full'], ['cloudLive', 'Pictures kept', 'per request'], ['maxTokens', 'Reply length', 'tokens at most'],
];

/** Settings > Assistant > Advanced: the tool loop's limits (settings.assistant.advanced, only the changed keys; an empty field is
 * the default, shown as its placeholder). */
function AdvancedFields({ value: a, edit }) {
  const own = a.advanced ?? {};
  const set = (k, v) => {
    const { [k]: _old, ...rest } = own;
    edit({ advanced: v === '' || v === undefined ? rest : { ...rest, [k]: v } });
  };
  const num = (k, cls = 'w-28') => (
    <Input type="number" aria-label={k} className={`h-8 ${cls}`} min={NUMBERS[k][1]} max={NUMBERS[k][2]} placeholder={String(ADVANCED[k])}
      value={own[k] ?? ''} onChange={(e) => set(k, e.target.value === '' ? '' : Number(e.target.value))} />
  );
  const limit = own.limitCalls ?? ADVANCED.limitCalls;
  return (
    <details className="col-span-2" data-assistant-advanced>
      <summary className="cursor-pointer text-muted-foreground">Advanced</summary>
      <div className={`mt-2 ${FIELDS}`}>
        <Label htmlFor="set-asst-limit" className="text-muted-foreground">Tool calls</Label>
        <div className="flex items-center gap-2">
          <Switch id="set-asst-limit" checked={limit} onCheckedChange={(on) => set('limitCalls', on === ADVANCED.limitCalls ? undefined : on)} />
          <Label htmlFor="set-asst-limit">At most</Label>
          {num('maxCalls', 'w-20')}
          <span className="text-sm text-muted-foreground">per request. A batch of calls counts as one.</span>
        </div>
        {ADVANCED_FIELDS.map(([k, label, unit]) => [
          <Label key={`${k}-l`} className="text-muted-foreground">{label}</Label>,
          <div key={k} className="flex items-center gap-2">{num(k)}<span className="text-sm text-muted-foreground">{unit}</span></div>,
        ])}
        <span />
        <div className="flex items-center gap-2">
          <Switch id="set-asst-repeat" checked={own.repeatStop ?? ADVANCED.repeatStop} onCheckedChange={(on) => set('repeatStop', on ? undefined : false)} />
          <Label htmlFor="set-asst-repeat">Stop a turn when the same call repeats or fails twice</Label>
        </div>
        <span />
        <div><Button type="button" variant="outline" size="sm" disabled={!Object.keys(own).length} onClick={() => edit({ advanced: {} })}>Reset to defaults</Button></div>
        <span />
        <span className="max-w-[36rem] text-xs text-muted-foreground">
          {CLI[a.provider] ? `${CLI[a.provider].label} uses only the tool call limit. It handles the rest itself.`
            : 'Higher numbers send more to the model on each request and use more tokens.'}
        </span>
      </div>
    </details>
  );
}

export const PERMISSION_HINT = {
  standard: 'Standard. Makes changes you can undo. Asks before deleting.',
  ask: 'Ask first. Asks before every change.',
  readonly: 'Read only. Reads and answers. Changes nothing.',
  all: 'Allow all. Does everything without asking, deleting included.',
};
// While Auto-approve assistant edits is off, edits to drafts wait as suggestions (docs/wiki/suggestions.md Setting).
export const SUGGEST_HINT = {
  ...PERMISSION_HINT,
  standard: 'Standard. Edits to drafts wait as suggestions. Asks before deleting drafts, flowcharts, tags, folders or threads.',
  ask: 'Ask first. Edits to drafts wait as suggestions. Asks before every other change.',
  all: 'Allow all. Edits to drafts wait as suggestions. Asks only when an agent accepts them or changes a flowchart a draft shows.',
};

/** settings.assistant's Qwen Cloud fields as saved: the key trimmed, the enabled models (at least the default), the chat panel's
 * model one of them. */
function qwenFields(a) {
  const qwenModels = [...new Set((a.qwenModels ?? []).map((m) => m.trim()).filter(Boolean))];
  if (!qwenModels.length) qwenModels.push(ASSISTANT_DEFAULTS.qwenModel);
  return { qwenKey: a.qwenKey.trim(), qwenModels, qwenModel: qwenModels.includes(a.qwenModel) ? a.qwenModel : qwenModels[0] };
}

/** assistant.status for `a`'s provider with its key or program and model (null while main answers; nothing for None), and
 * recheck() to ask a CLI or API key again (Check again). For API providers, also auto-validates the key via checkKey. */
export function useAssistantStatus(a) {
  const [status, setStatus] = useState(null);
  const [keyCheck, setKeyCheck] = useState(null);
  const provider = providerOf(a);
  const f = CLI[provider];
  const p = PROVIDER[provider];
  const [keyField, modelField] = f ? [f.path, f.model] : [p?.key, p?.model];
  const [fresh, setFresh] = useState(0);
  const keyVal = keyField ? (f ? pathValue(a[keyField]) : String(a[keyField] ?? '').trim()) : '';
  const modelVal = modelField ? String(a[modelField] ?? '').trim() : '';
  useEffect(() => {
    if (!keyField) {
      setStatus(null);
      setKeyCheck(null);
      return undefined;
    }
    let live = true;
    setStatus(null);
    window.api.assistant.status({ provider, [keyField]: keyVal, [modelField]: modelVal, fresh: fresh > 0 })
      .then((st) => live && setStatus(st), () => live && setStatus(null));
    if (!p) {
      setKeyCheck(null);
      return () => { live = false; };
    }
    if (!keyVal) {
      setKeyCheck(null);
      return () => { live = false; };
    }
    setKeyCheck({ checking: true });
    const timer = setTimeout(() => {
      window.api.assistant.checkKey({ provider, key: keyVal, fresh: fresh > 0 })
        .then((res) => live && setKeyCheck(res), (e) => live && setKeyCheck({ ok: false, message: e.message }));
    }, fresh > 0 ? 0 : 350);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [provider, keyField, keyVal, modelVal, fresh]);
  return [status, () => setFresh((n) => n + 1), keyCheck];
}

/** A provider's own fields (Settings > Assistant and the setup): a CLI's setup, or the API key and model. */
export function ProviderFields({ value: a, edit, status, recheck, keyCheck }) {
  const provider = providerOf(a);
  const p = PROVIDER[provider];
  if (CLI[provider]) return <CliSetup value={a} edit={edit} status={status} recheck={recheck} />;
  if (!p) return null;
  return <>
    <div className="flex items-center gap-2">
      <Label htmlFor="set-asst-key" className="w-16 text-muted-foreground">API key</Label>
      <Input id="set-asst-key" type="password" className="h-8 w-80" autoComplete="off" spellCheck={false} placeholder={p.from}
        value={a[p.key]} onChange={(e) => edit({ [p.key]: e.target.value })} />
      <Help>
        Your messages, drafts and board pictures go to {p.label} with this key.
        {provider === 'qwen' && ` To stay on the free tier, turn on Free quota only for each model on the Free Tier page. Calls then stop
          when a model's free quota runs out instead of being billed. Each model has its own quota, valid for 90 days.`}
      </Help>
      {provider === 'qwen' && (
        <a href="https://home.qwencloud.com/benefits" target="_blank" rel="noreferrer" data-qwen-free
          className="flex items-center gap-1 text-xs text-muted-foreground underline hover:text-foreground"><ExternalLink className="size-3" />Free Tier page</a>
      )}
    </div>
    {a[p.key].trim() && keyCheck && (
      <div className="flex items-center gap-2 pl-[4.5rem] text-xs" data-key-validation>
        {keyCheck.checking ? (
          <span className="text-muted-foreground">Validating key...</span>
        ) : keyCheck.ok ? (
          <span className="text-muted-foreground">Key verified.</span>
        ) : (
          <>
            <span className="text-destructive">{keyCheck.message}</span>
            <Button type="button" size="xs" variant="outline" onClick={recheck}>Check again</Button>
          </>
        )}
      </div>
    )}
    {provider === 'qwen' ? <QwenModels value={a} edit={edit} /> : (
      <div className="flex items-center gap-2">
        <Label htmlFor="set-asst-model" className="w-16 text-muted-foreground">Model</Label>
        <Input id="set-asst-model" className="h-8 w-80" spellCheck={false} placeholder={p.model0}
          value={a[p.model]} onChange={(e) => edit({ [p.model]: e.target.value })} />
      </div>
    )}
  </>;
}

/** settings.assistant `a` as saved (Settings' Save and the setup): normalized profiles, the provider a known one, keys and paths
 * trimmed, an empty model back to its default. */
export const assistantFields = (a) => {
  const norm = normalizeAssistant({ ...ASSISTANT_DEFAULTS, ...a, provider: providerOf(a) });
  return {
    ...norm,
    ...qwenFields(norm),
    googleKey: norm.googleKey.trim(), googleModel: norm.googleModel.trim() || 'gemini-3.8-flash',
    deepseekKey: norm.deepseekKey.trim(), deepseekModel: norm.deepseekModel.trim() || 'deepseek-flash',
    claudePath: pathValue(norm.claudePath), claudeModel: norm.claudeModel.trim(),
    codexPath: pathValue(norm.codexPath), codexModel: norm.codexModel.trim(),
    agyPath: pathValue(norm.agyPath), agyModel: norm.agyModel.trim(),
  };
};

/** Settings > Assistant (SPEC §7i): the provider, its profiles, API key or CLI and model with auto-validation, permissions, and
 * writing guide. Provider and profile switches and edits persist across switches. `value` is the dialog's copy of settings.assistant. */
function AssistantSection({ value: a, onChange }) {
  const saveTimer = useRef(null);
  const latestRef = useRef(a);
  latestRef.current = a;
  useEffect(() => () => {
    if (saveTimer.current) {
      clearTimeout(saveTimer.current);
      saveAssistant(assistantFields(latestRef.current));
    }
  }, []);
  const persistNow = (next) => {
    if (saveTimer.current) {
      clearTimeout(saveTimer.current);
      saveTimer.current = null;
    }
    saveAssistant(assistantFields(next));
  };
  const edit = (patch) => {
    const next = patchAssistant(latestRef.current, patch);
    latestRef.current = next;
    onChange(next);
    if (saveTimer.current) clearTimeout(saveTimer.current);
    saveTimer.current = setTimeout(() => {
      saveTimer.current = null;
      saveAssistant(assistantFields(latestRef.current));
    }, 350);
  };
  const replace = (next) => {
    const norm = normalizeAssistant(next);
    latestRef.current = norm;
    onChange(norm);
    persistNow(norm);
  };
  const pickProvider = (v) => replace(switchProvider(latestRef.current, v));
  const provider = providerOf(a);
  const p = PROVIDER[provider] ?? {};
  const f = CLI[provider];
  const [status, recheck, keyCheck] = useAssistantStatus(a);
  const resetPanel = () => {
    edit({ panel: null });
    saveAssistant({ panel: null });
  };
  // Saved at once: the executor reads them at the assistant's next call. Cancel puts them back (AT_ONCE).
  const savePermission = (patch) => {
    onChange((v) => patchAssistant(v, patch));
    saveAssistant(patch);
  };
  // data-agent-deny: the assistant never changes its own settings (assistant-coverage §5).
  if (provider === 'none') return (
    <div className={FIELDS} data-agent-deny>
      <Label className="self-start pt-2 text-muted-foreground">Provider</Label>
      <div className="grid gap-1.5" data-assistant-provider>
        <Pick label="Assistant provider" value={provider} onChange={pickProvider} options={PROVIDERS} className="w-48" />
        <span className="max-w-[36rem] text-xs text-muted-foreground">The assistant is off. The chat button and its key are hidden.</span>
      </div>
    </div>
  );
  const apiStatusText = !status ? 'Checking...'
    : !status.ready ? `Add your ${p.label} API key above`
      : keyCheck?.checking ? `Validating ${p.label} key...`
        : keyCheck && !keyCheck.ok ? keyCheck.message
          : `Using ${status.providerLabel}, ${status.model?.label === 'Default' ? 'its default model' : status.model?.label}`;
  return (
    <div className={FIELDS} data-agent-deny>
      <Label className="self-start pt-2 text-muted-foreground">Provider</Label>
      <div className="grid gap-1.5" data-assistant-provider>
        <Pick label="Assistant provider" value={provider} onChange={pickProvider} options={PROVIDERS} className="w-48" />
        <ProviderFields value={a} edit={edit} status={status} recheck={recheck} keyCheck={keyCheck} />
      </div>
      <Label className="text-muted-foreground">Status</Label>
      <div className="flex items-center gap-2" data-assistant-status>
        {f ? (!status ? 'Checking...' : status.ready ? `Using ${status.providerLabel}, ${status.model?.label === 'Default' ? 'its default model' : status.model?.label}`
          : status.state === 'not_found' ? `${f.label} is not installed` : `${f.label} is not signed in`)
          : <span className={!f && status?.ready && keyCheck && !keyCheck.ok ? 'text-destructive' : undefined}>{apiStatusText}</span>}
      </div>
      <Label className="self-start pt-2 text-muted-foreground">Permissions</Label>
      <div className="grid gap-1.5" data-assistant-permission>
        <Pick label="Assistant permissions" value={a.permission} onChange={(permission) => savePermission({ permission })} options={PERMISSIONS} className="w-48" />
        <span className="max-w-[36rem] text-xs text-muted-foreground" data-permission-hint>
          {(a.autoApproveEdits === true ? PERMISSION_HINT : SUGGEST_HINT)[a.permission]}
        </span>
        <div className="flex items-start gap-2">
          <Switch id="set-asst-auto" className="mt-0.5" checked={a.autoApproveEdits === true} onCheckedChange={(on) => savePermission({ autoApproveEdits: on })} />
          <div className="grid gap-0.5">
            <Label htmlFor="set-asst-auto">Auto-approve assistant edits</Label>
            <span className="max-w-[36rem] text-xs text-muted-foreground">
              When this is off, edits from the assistant and MCP clients wait in the draft as suggestions until you accept or reject them.
              When it is on, MCP clients also delete without asking.
            </span>
          </div>
        </div>
        <div className="flex items-start gap-2">
          <Switch id="set-asst-ui" className="mt-0.5" checked={a.uiControl !== false} onCheckedChange={(on) => savePermission({ uiControl: on })} />
          <div className="grid gap-0.5">
            <Label htmlFor="set-asst-ui">Let the assistant use on-screen controls</Label>
            <span className="text-xs text-muted-foreground">Lets it click and type in the app when no command fits.</span>
          </div>
        </div>
        <div className="flex items-start gap-2">
          <Switch id="set-asst-picture" className="mt-0.5" checked={a.pictureAfterWrite !== false} onCheckedChange={(on) => savePermission({ pictureAfterWrite: on })} />
          <div className="grid gap-0.5">
            <Label htmlFor="set-asst-picture">Show the assistant the board after each change</Label>
            <span className="text-xs text-muted-foreground">It checks its work on a picture of the board. Each picture uses about 1,000 tokens.</span>
          </div>
        </div>
        <ProviderSearch value={a} provider={provider} save={savePermission} />
      </div>
      <Label className="self-start pt-0.5 text-muted-foreground">Writing</Label>
      <div className="flex items-start gap-2" data-assistant-guide>
        <Checkbox id="set-asst-guide" className="mt-0.5" checked={a.humanWriting !== false} onCheckedChange={(v) => savePermission({ humanWriting: v === true })} />
        <div className="grid gap-0.5">
          <Label htmlFor="set-asst-guide">Follow the human writing guide</Label>
          <span className="max-w-[36rem] text-xs text-muted-foreground">
            Sends EasyWriter's writing guide with every message, on every provider. It adds about 5,000 tokens to each request.
          </span>
        </div>
      </div>
      <Label className="text-muted-foreground">Chat panel</Label>
      <div><Button type="button" variant="outline" size="sm" disabled={!a.panel} onClick={resetPanel}>Reset chat panel position</Button></div>
      <AdvancedFields value={a} edit={edit} />
    </div>
  );
}

/** The provider's own web search (settings.assistant.providerSearch, assistant/search.js), off by default; switched off and
 * named as missing for a provider without one. */
function ProviderSearch({ value: a, provider, save }) {
  const name = PROVIDER_SEARCH[provider];
  const label = PROVIDER[provider]?.label ?? CLI[provider]?.label;
  return (
    <div className="flex items-start gap-2" data-provider-search>
      <Switch id="set-asst-search" className="mt-0.5" disabled={!name} checked={!!name && a.providerSearch === true} onCheckedChange={(on) => save({ providerSearch: on })} />
      <div className="grid gap-0.5">
        <div className="flex items-center gap-1">
          <Label htmlFor="set-asst-search">Let the provider search the web itself</Label>
          <Help>
            {name ? `${name} searches with its own tool, and you cannot watch these searches in the browser. ${CLI[provider]
              ? `Signed in with a plan, its searches use the plan's usage; signed in with an API key, ${name} bills each search.`
              : `${name} bills each search.`}`
              : 'Some providers can search the web with their own tool.'}
            {' The assistant can always search in a browser tab you can open from the browser button.'}
          </Help>
        </div>
        {!name && <span className="text-xs text-muted-foreground">Not available for {label}.</span>}
      </div>
    </div>
  );
}

// The section nav: one entry per <Section> in the dialog, in the same order ([id, nav label, icon]).
const AGENT_PORT = 47823; // settings.agent.port when unset (main's src/agent-server.js PORT)

function mcpInstallPrompt({ url, stdio }) {
  const parts = [
    'Install the EasyWriter MCP server (`easywriter`) in your active MCP configuration so you can read and edit my EasyWriter drafts and boards.',
    '',
    'Connection details:',
    '- Server name: easywriter',
    `- Streamable HTTP URL: ${url}`,
  ];
  if (stdio) {
    parts.push('- Stdio JSON config (preferred when your client supports local stdio servers):', stdio);
  }
  parts.push(
    '',
    'Add this server to the MCP config for your harness (for example `.mcp.json`, `mcp_config.json`, `claude_desktop_config.json`, `config.toml` under `[mcp_servers.easywriter]`, or your CLI `mcp add` command), keeping any existing servers intact, then confirm once connected.',
  );
  return parts.join('\n');
}

/** Settings > MCP (SPEC §8 Agents): the switch, the port, and how to connect an MCP client, by URL, by the stdio
 * config main reports, or by copying a cross-provider install prompt, shown while the switch is on. The
 * URL follows the port field; the status is the saved settings' own. */
function AgentsSection({ enabled, setEnabled, port, setPort }) {
  const [st, setSt] = useState(null);
  const [showServer, setShowServer] = useState(false);
  const [showPrompt, setShowPrompt] = useState(false);
  useEffect(() => { window.api.agent.status().then(setSt, () => {}); }, []);
  const url = `http://127.0.0.1:${port}/mcp`;
  const stdio = st?.stdio && JSON.stringify({ mcpServers: { easywriter: st.stdio } }, null, 2);
  const prompt = mcpInstallPrompt({ url, stdio });
  const unsaved = st && (enabled !== st.on || (enabled && Number(port) !== st.port));
  const state = !st ? 'Checking...' : !st.on ? 'Off' : st.url ? `Listening on port ${st.port}` : st.error ?? 'Starting...';
  return (
    <div className="grid gap-4" data-agent-deny>
      <div className="flex items-start gap-2">
        <Switch id="set-agents" className="mt-0.5" checked={enabled} onCheckedChange={setEnabled} />
        <div className="grid gap-0.5">
          <Label htmlFor="set-agents">Allow MCP clients</Label>
          <span className="max-w-[36rem] text-xs text-muted-foreground">
            Lets MCP clients work in this app. Any program on this computer can connect while this is on. Their edits to drafts
            wait as suggestions and their deletes ask you, unless Auto-approve assistant edits is on in Settings &gt; Assistant.
          </span>
        </div>
      </div>
      {enabled && <div className={FIELDS}>
        <Label htmlFor="set-agents-port" className="text-muted-foreground">Port</Label>
        <Input id="set-agents-port" type="number" min={1024} max={65535} step={1} className="h-8 w-28" value={port}
          onChange={(e) => setPort(e.target.value)} />
        <Label className="text-muted-foreground">Status</Label>
        <span data-agent-status>{state}{unsaved && <span className="text-muted-foreground">. Save to apply your changes.</span>}</span>
        <Label htmlFor="set-agents-url" className="self-start pt-2 text-muted-foreground">Server URL</Label>
        <div className="grid gap-1.5">
          <div className="flex items-center gap-2">
            <Input id="set-agents-url" readOnly className="h-8 w-80 font-mono text-xs" value={url} onFocus={(e) => e.target.select()} />
            <Button type="button" variant="outline" size="sm" onClick={() => copy(url)}>Copy</Button>
          </div>
          <span className="text-xs text-muted-foreground">For clients that connect to a URL (Streamable HTTP).</span>
        </div>
        <Label className="self-start pt-2 text-muted-foreground">MCP Server</Label>
        <div className="grid gap-1.5">
          <div className="flex items-center gap-2">
            <Button type="button" variant="outline" size="sm" onClick={() => setShowServer((v) => !v)}>{showServer ? 'Hide' : 'View'}</Button>
            <Button type="button" variant="outline" size="sm" disabled={!stdio} onClick={() => copy(stdio)}>Copy</Button>
          </div>
          {showServer && (
            <pre className="max-h-48 max-w-[36rem] overflow-auto rounded-md border bg-muted/40 p-2 font-mono text-xs select-text" data-agent-stdio>
              {stdio ?? (st ? 'Move EasyWriter to Applications to use this. Its path changes until then.' : 'Checking...')}
            </pre>
          )}
          <span className="text-xs text-muted-foreground">For clients that start the server themselves. Paste it into their MCP config.</span>
        </div>
        <Label className="self-start pt-2 text-muted-foreground">Install prompt</Label>
        <div className="grid gap-1.5">
          <div className="flex items-center gap-2">
            <Button type="button" variant="outline" size="sm" onClick={() => setShowPrompt((v) => !v)}>{showPrompt ? 'Hide' : 'View'}</Button>
            <Button type="button" variant="outline" size="sm" onClick={() => copy(prompt)}>Copy</Button>
          </div>
          {showPrompt && (
            <pre className="max-h-48 max-w-[36rem] overflow-auto rounded-md border bg-muted/40 p-2 font-mono text-xs whitespace-pre-wrap select-text" data-agent-prompt>
              {prompt}
            </pre>
          )}
          <span className="text-xs text-muted-foreground">Simply paste the install prompt into AI chat to install MCP with agent.</span>
        </div>
      </div>}
    </div>
  );
}

const SECTIONS = [['general', 'General', SlidersHorizontal], ['motion', 'Motion', Sparkles], ['presets', 'Presets', Type], ['tags', 'Tags', Tags], ['dictation', 'Dictation', Mic],
  ['assistant', 'Assistant', MessageSquare], ['agents', 'MCP', Bot], ['browser', 'Browser', Globe], ['keybinds', 'Keybinds', Keyboard],
  ['integrations', 'Integrations', Puzzle], ['github', 'GitHub backup', CloudUpload]];

/** Settings > GitHub backup (SPEC §4b). Logging in and out happens at once (GitHub's device flow: GitHubCode copies the code
 * and opens GitHub's page, where the user enters it); the rest is saved with Save. The picked repository is checked at once, and
 * `setProblem` gets why it cannot be used ('' when it can). Push now syncs with the saved settings. */
function GitHubSection({ value: g, onChange, setProblem }) {
  const edit = (patch) => onChange({ ...g, ...patch });
  const [st, setSt] = useGitHubStatus();
  const [code, setCode] = useState(null);
  const [starting, setStarting] = useState(false);
  const login = st?.login;
  const { repos, loadRepos, check } = useRepos(login, g.repo);
  // Only a repository that can never work stops Save; one GitHub cannot be reached for now is checked again by each sync.
  useEffect(() => {
    setProblem(!g.enabled || !login ? '' : !g.repo ? 'Choose a repository for the GitHub backup.' : check?.refused ? check.error : '');
  }, [g.enabled, g.repo, login, check]);

  const startLogin = async () => {
    setStarting(true);
    try {
      setCode(await window.api.github.login());
      setSt(await window.api.github.loginWait());
    } catch (e) {
      if (!/cancelled/.test(ipcMessage(e))) toast.error(ipcMessage(e));
    }
    setCode(null);
    setStarting(false);
  };
  const logout = () => window.api.github.logout().then(() => window.api.github.status().then(setSt));
  const pushNow = () => window.api.github.syncNow().then(() => toast('Pushed to GitHub'), (e) => toast.error(ipcMessage(e)));
  const saved = st?.enabled && st.repo === g.repo && g.enabled;
  const state = st?.busy ? 'Syncing...' : st?.error ? st.error : st?.lastSync
    ? `Last synced ${new Date(st.lastSync).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}` : 'Not synced yet';

  if (!st) return <span className="text-sm text-muted-foreground">Checking...</span>;
  return (
    <div className="grid gap-4" data-agent-deny>
      <div className={FIELDS}>
        <Label className="text-muted-foreground">Account</Label>
        {login ? (
          <div className="flex items-center gap-2">
            <span className="text-sm">{login}</span>
            <Button type="button" variant="outline" size="sm" onClick={logout}>Log out</Button>
          </div>
        ) : code ? <GitHubCode code={code} onCancel={logout} /> : (
          <div className="flex items-center gap-2">
            <Button type="button" variant="outline" size="sm" disabled={!st.configured || starting} onClick={startLogin}><GitHubMark />Log in with GitHub...</Button>
            {!st.configured && <span className="text-xs text-muted-foreground">This build has no GitHub app ID.</span>}
          </div>
        )}
      </div>
      {login && <>
        <div className="flex items-start gap-2">
          <Switch id="set-github" className="mt-0.5" checked={g.enabled} onCheckedChange={(v) => edit({ enabled: v })} />
          <div className="grid gap-0.5">
            <Label htmlFor="set-github">Back up to GitHub</Label>
            <span className="max-w-[36rem] text-xs text-muted-foreground">
              Drafts with their undo history, plans, flowcharts, prefabs, projects and tags go to a private repository of yours.
            </span>
          </div>
        </div>
        {g.enabled && <div className={FIELDS}>
          <Label className="self-start pt-2 text-muted-foreground">Repository</Label>
          <RepoPicker repo={g.repo} onPick={(repo) => edit({ repo })} repos={repos} loadRepos={loadRepos} check={check} />
          <Label htmlFor="set-github-every" className="text-muted-foreground">Push every</Label>
          <div className="flex items-center gap-2">
            <Input id="set-github-every" type="number" min={0.5} max={1440} step={0.5} className="h-8 w-28" value={g.minutes}
              onChange={(e) => edit({ minutes: e.target.value })} />
            <span className="text-xs text-muted-foreground">minutes, when something changed (0.5 is 30 seconds)</span>
          </div>
          <Label className="text-muted-foreground">On close</Label>
          <Pick label="On close" value={g.onClose} onChange={(onClose) => edit({ onClose })} className="w-44"
            options={[['ask', 'Ask to push'], ['push', 'Push'], ['skip', "Don't push"]]} />
          <Label className="text-muted-foreground">Status</Label>
          <div className="flex items-center gap-2">
            <span className={`text-sm ${st.error && !st.busy ? 'text-destructive' : ''}`}>{saved ? state : 'Save to start the backup.'}</span>
            {saved && <Button type="button" variant="outline" size="sm" disabled={st.busy} onClick={pushNow}>Push now</Button>}
          </div>
        </div>}
      </>}
    </div>
  );
}

/** This copy's version, at the top of Settings > General (the user, 2026-10-26). */
function AppVersion() {
  const [version, setVersion] = useState(null);
  useEffect(() => {
    window.api.update.version().then(setVersion, () => {});
  }, []);
  return version && <p className="text-xs text-muted-foreground tabular-nums" data-app-version>EasyWriter {version}</p>;
}

/** A titled section of the dialog's scrolling column. The last one is at least the column's height past its
 * top border, so every section can be scrolled to just below its border (jump in SettingsDialog). */
function Section({ id, title, hint, lead, children }) {
  return (
    <section data-section={id} aria-labelledby={`set-sec-${id}`} className="flex flex-col gap-3 border-t py-6 first:border-t-0 first:pt-0 last:min-h-[calc(100%_+_1px)]">
      {lead}
      <div className="grid gap-1.5">
        <h3 id={`set-sec-${id}`} className="text-sm leading-none font-semibold">{title}</h3>
        {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
      </div>
      {children}
    </section>
  );
}

// What Settings saves at once instead of with Save, so the app shows it or the assistant's next call reads it: the UI scale,
// theme, palette and motion, and the assistant's permissions and chat panel place. Cancel (or Escape) puts them back as they
// were when it opened; main writes settings in order, so that lands after any of those saves still on its way.
const AT_ONCE = ['uiScale', 'uiTheme', 'palette', 'reduceMotion', 'motion'];
const AT_ONCE_ASSISTANT = ['permission', 'autoApproveEdits', 'uiControl', 'pictureAfterWrite', 'providerSearch', 'humanWriting', 'panel'];
const undoAtOnce = (s) => {
  const was = { ...ASSISTANT_DEFAULTS, ...s.assistant };
  changeSettings({
    ...Object.fromEntries(AT_ONCE.map((k) => [k, s[k]])),
    assistant: { ...getState().settings.assistant, ...Object.fromEntries(AT_ONCE_ASSISTANT.map((k) => [k, was[k]])) },
  });
};

/** Settings + presets manager, scrolled to `section` (a SECTIONS id) when given. Closes with the settings patch, or null
 * (Cancel, which undoes what it saved at once). */
export function SettingsDialog({ settings: s, section, onClose }) {
  const close = (values) => {
    if (!values) undoAtOnce(s);
    onClose(values);
  };
  // Known ids only: settings.set refuses others, and main keeps a stored flag this build does not know.
  const [ints, setInts] = useState(() => Object.fromEntries(INTEGRATIONS.map((i) => [i.id, { ...s.integrations?.[i.id], enabled: s.integrations?.[i.id]?.enabled === true }])));
  // Integrations' own sections (integrations/ui.js), after GitHub: each shows, checks and saves only while its integration is
  // switched on here. `extra` holds each one's value, keyed by section id.
  const [extra, setExtra] = useState(() => Object.fromEntries(settingsSections().map((x) => [x.id, x.read(s)])));
  const shown = settingsSections().filter((x) => ints[x.integration]?.enabled);
  const sections = [...SECTIONS, ...shown.map((x) => [x.id, x.title, x.icon])];
  const [pageWidth, setPageWidth] = useState(String(s.pageWidth ?? DEFAULT_PAGE_WIDTH));
  const [theme, setTheme] = useState(s.theme !== 'light' ? 'dark' : 'light');
  const [baseFont, setBaseFont] = useState(fontValue(s.baseFont));
  const [baseSize, setBaseSize] = useState(sizeValue(s.baseSize));
  const [historyLimit, setHistoryLimit] = useState(String(s.historyLimit));
  const [dictation, setDictation] = useState(() => ({ ...DICTATION_DEFAULTS, ...s.dictation }));
  const [assistant, setAssistant] = useState(() => normalizeAssistant({ ...ASSISTANT_DEFAULTS, ...s.assistant }));
  const [agents, setAgents] = useState(!!s.agent?.enabled);
  const [agentPort, setAgentPort] = useState(String(s.agent?.port ?? AGENT_PORT));
  const [idleOpacity, setIdleOpacity] = useState(s.browserIdleOpacity ?? 70);
  const [autoTab, setAutoTab] = useState(!!s.browserAutoTab);
  const [notchFloor, setNotchFloor] = useState(s.browserNotchFloor !== false);
  const [autoUpdate, setAutoUpdate] = useState(!!s.autoUpdate);
  const [keybinds, setKeybinds] = useState(() => effective(DEFS, s[keybindsKey()]));
  const [github, setGithub] = useState(() => {
    const g = { enabled: false, repo: '', intervalSec: 300, onClose: 'ask', ...s.github };
    return { enabled: g.enabled, repo: g.repo, onClose: g.onClose, minutes: String(g.intervalSec / 60) };
  });
  const [githubProblem, setGithubProblem] = useState('');
  const [rows, setRows] = useState(() => s.presets.map(presetRow));
  const edit = (key, patch) => setRows((list) => list.map((r) => (r.key === key ? { ...r, ...patch } : r)));
  const [tagRows, setTagRows] = useState(() => tagList(s).map(tagRow));
  const [newTag, setNewTag] = useState(() => defaultTag(s)?.id ?? ''); // settings.defaultTag
  const editTag = (key, patch) => setTagRows((list) => list.map((r) => (r.key === key ? { ...r, ...patch } : r)));
  const moveTag = (i, by) => setTagRows((list) => {
    const out = [...list];
    [out[i], out[i + by]] = [out[i + by], out[i]];
    return out;
  });
  // A tag that drafts carry or plan columns follow is deleted only after a confirmation; those drafts are untagged on Save
  // (draftTags below) and the plan store unmaps those columns (plans.js).
  const deleteTag = async (r, i) => {
    const used = draftsWithTag(s, projectItems(getState()), r.id).length;
    const cols = columnsFollowing(r.id);
    if ((used || cols) && !(await confirmDialog({
      title: `Delete the tag "${r.name.trim() || `Tag ${i + 1}`}"?`,
      description: [used && 'The drafts and plans that carry it become untagged. None of them is deleted.',
        cols && `${cols === 1 ? '1 plan column stops' : `${cols} plan columns stop`} following it (their tickets stay; linked drafts move to No status).`].filter(Boolean).join(' '),
      confirmText: 'Delete tag',
      destructive: true,
    }))) return;
    setTagRows((list) => list.filter((x) => x.key !== r.key));
  };

  // Section nav: a click scrolls the column to the section; scrolling highlights the section at the column's top (the last
  // one once the end is reached).
  const pane = useRef(null);
  const [active, setActive] = useState(sections.some(([id]) => id === section) ? section : sections[0][0]);
  // Opening draws only the sections up to the one it opens at (General and Motion at least): all of them at once took one
  // 100-160 ms task. The rest mount one frame later in a transition, and Keybinds (2,100 of the 3,200 nodes) one frame after
  // that, so no task runs past 50 ms; Keybinds comes first only when Settings opens at it. A nav jump past `first` or to or
  // past Keybinds mounts everything first, so the offsets it reads are final. Opened past Keybinds, the column scrolls to the
  // section again once Keybinds has mounted above it, unless a nav click came first (`moved`).
  const first = Math.max(1, sections.findIndex(([id]) => id === section));
  const at = (id) => sections.findIndex(([x]) => x === id);
  const kb = at('keybinds');
  const moved = useRef(false);
  const [stage, setStage] = useState(0); // 0: up to `first`; 1: the rest but Keybinds; 2: every section
  useEffect(() => {
    // Monotonic: a nav jump's flushSync to 2 is never undone by this frame's older callback.
    if (stage < 2) requestAnimationFrame(() => setTimeout(() => startTransition(() => setStage((n) => Math.max(n, stage + 1)))));
    else if (!moved.current && at(section) > kb) jump(section, true);
  }, [stage]);
  const show = (id) => stage === 2 || (id === 'keybinds' ? at(id) === first : at(id) <= first || stage === 1);
  const spy = () => {
    const el = pane.current;
    const secs = [...el.children];
    const end = el.scrollTop + el.clientHeight >= el.scrollHeight - 2;
    setActive((end ? secs.at(-1) : secs.findLast((x) => x.offsetTop <= el.scrollTop + 4)).dataset.section);
  };
  // `opening`: the jump to the section Settings opens at (instant, and no flushSync while React commits).
  const jump = (id, opening = false) => {
    if (!opening) {
      moved.current = true;
      if (stage < 2 && (at(id) > first || at(id) >= kb)) flushSync(() => setStage(2));
    }
    // A section that is not rendered (an integration that is off): the first one.
    const sec = pane.current.querySelector(`:scope > [data-section="${id}"]`) ?? pane.current.firstElementChild;
    // Just below the section's top border: its heading lands 1.5rem (its padding) below the column's top.
    pane.current.scrollTo({ top: sec.offsetTop + sec.clientTop, behavior: opening || !motion('scroll') ? 'auto' : 'smooth' });
  };
  // Opened at a section: the column scrolls there as it mounts (the dialog's portal mounts after this component's first commit).
  // The column takes the focus as it mounts, so the dialog opens with no field focused and the keys scroll it.
  const paneRef = useCallback((el) => {
    pane.current = el;
    el?.focus({ preventScroll: true });
    if (el && section) jump(section, true);
  }, []);

  // "Start the tutorial" saves like Save (its error shown and the tutorial not started when a field is invalid), then Settings
  // closes and the tutorial starts. A plain button, not a submit button: Enter in a field must not start it. The flag is set only
  // for the click's own submit (dispatched synchronously); one the browser blocks (a number field out of range) must not leave it set.
  const tutorial = useRef(false);
  const setup = useRef(false); // Run setup again: the same, then the setup opens
  const validate = () => {
    const problem = shown.map((x) => x.check(extra[x.id])).find(Boolean);
    if (problem) return problem;
    const pw = Number(pageWidth);
    if (!(Number.isInteger(pw) && pw >= 320 && pw <= 4000)) return 'Page width must be a whole number between 320 and 4000.';
    if (dictation.serverUrl.trim() && !URL_RE.test(dictation.serverUrl.trim())) return 'The dictation server URL must start with http:// or https://.';
    if (!/^\d+$/.test(agentPort) || Number(agentPort) < 1024 || Number(agentPort) > 65535) return 'The agents port must be a whole number between 1024 and 65535.';
    if (!(Number(github.minutes) >= 0.5 && Number(github.minutes) <= 1440)) return 'Push every must be between 0.5 and 1440 minutes.';
    if (githubProblem) return githubProblem;
    return /^\d+$/.test(historyLimit) && Number(historyLimit) <= 500 ? '' : 'Undo history must be a whole number between 0 and 500.';
  };
  const result = () => ({
    integrations: ints,
    // An integration's keys only while it is on: with it off, Save leaves them as stored.
    ...Object.assign({}, ...shown.map((x) => x.write(extra[x.id]))),
    pageWidth: Number(pageWidth),
    theme,
    baseFont,
    baseSize: Number(baseSize),
    historyLimit: Number(historyLimit),
    presets: rows.map(readRow),
    tags: tagRows.map(readTag),
    defaultTag: tagRows.some((r) => r.id === newTag) ? newTag : '', // a deleted tag: none
    draftTags: pruneMap(s.draftTags, projectItems(getState()), tagRows),
    dictation: { ...dictation, serverPath: pathValue(dictation.serverPath), modelPath: pathValue(dictation.modelPath), serverUrl: dictation.serverUrl.trim() },
    assistant: {
      ...assistantFields(assistant),
    },
    agent: { ...s.agent, enabled: agents, port: Number(agentPort) },
    browserIdleOpacity: idleOpacity,
    browserAutoTab: autoTab,
    browserNotchFloor: notchFloor,
    autoUpdate,
    [keybindsKey()]: overridesOf(DEFS, keybinds), // §7k: only the changed bindings, a Mac's under keybindsMac
    github: { enabled: github.enabled, repo: github.repo, onClose: github.onClose, intervalSec: Math.round(Number(github.minutes) * 60) },
  });

  return (
    // Fixed height, centred in the room below the 34 px title strip (+17 px) with a 1rem margin; only the right column scrolls.
    <FormDialog title="Settings" okText="Save" validate={validate} onClose={close}
      result={() => { if (tutorial.current) startTutorial(); if (setup.current) runSetup(); return result(); }}
      className="top-[calc(50%_+_17px)] h-[min(60rem,calc(100vh_-_34px_-_2rem))] p-6 sm:max-w-[min(68rem,calc(100vw_-_2rem))] *:data-[slot=dialog-close]:top-5 *:data-[slot=dialog-close]:right-5 [&>form]:gap-4">
      <div className="grid min-h-0 grid-cols-[11rem_minmax(0,1fr)] gap-6">
        <nav aria-label="Settings sections" className="flex flex-col gap-1">
          {sections.map(([id, label, Icon]) => (
            <Button key={id} type="button" variant="ghost" size="sm" aria-current={active === id || undefined} onClick={() => jump(id)}
              className="justify-start text-muted-foreground aria-[current=true]:bg-accent aria-[current=true]:text-accent-foreground">
              <Icon />{label}
            </Button>
          ))}
        </nav>
        {/* -ml-1 pl-1: room for the 3 px focus ring of controls at the left edge, which the scroll box would clip */}
        <div ref={paneRef} tabIndex={-1} onScroll={spy} className="relative -ml-1 min-h-0 overflow-y-auto pr-3 pl-1 outline-none" data-settings-pane>
          <Section id="general" title="General" lead={<AppVersion />}>
            <div className={FIELDS}>
              <UiTheme />
              <UiPalette />
              <UiScale />
              <Label className="text-muted-foreground">Page theme</Label>
              <Pick label="Page theme" value={theme} onChange={setTheme} options={[['dark', 'Dark'], ['light', 'Light']]} />
              <Label htmlFor="set-page-width" className="text-muted-foreground">Page width</Label>
              <div className="flex items-center gap-2">
                <Input id="set-page-width" type="number" min={320} max={4000} step={1} className="h-8 w-28" value={pageWidth}
                  onChange={(e) => setPageWidth(e.target.value)} />
                px
                <Button type="button" variant="outline" size="sm" onClick={() => setPageWidth(String(DEFAULT_PAGE_WIDTH))}>Reset</Button>
              </div>
              <Label className="text-muted-foreground">Base font</Label>
              <Pick label="Base font" value={baseFont} onChange={setBaseFont} options={fontOptions('Default')} className="w-44" />
              <Label className="text-muted-foreground">Base size</Label>
              <Pick label="Base size" value={baseSize} onChange={setBaseSize} options={sizeOptions} className="w-24" />
              <Label htmlFor="set-history" className="text-muted-foreground">Undo history</Label>
              <div className="flex items-center gap-2">
                <Input id="set-history" type="number" min={0} max={500} step={1} className="h-8 w-28" value={historyLimit}
                  onChange={(e) => setHistoryLimit(e.target.value)} />
                <span className="text-xs text-muted-foreground">Steps kept per draft, also after closing the app (0 = none after closing)</span>
              </div>
              <Label className="text-muted-foreground">Tutorial</Label>
              <div>
                <Button type="button" variant="outline" size="sm" onClick={(e) => { tutorial.current = true; e.currentTarget.form.requestSubmit(); tutorial.current = false; }}>Start the tutorial</Button>
              </div>
              <Label className="text-muted-foreground">Setup</Label>
              <div>
                <Button type="button" variant="outline" size="sm" onClick={(e) => { setup.current = true; e.currentTarget.form.requestSubmit(); setup.current = false; }}>Run setup again</Button>
              </div>
            </div>
            <div className="flex items-start gap-2">
              <Switch id="set-auto-update" className="mt-0.5" checked={autoUpdate} onCheckedChange={setAutoUpdate} />
              <div className="grid gap-0.5">
                <Label htmlFor="set-auto-update">Download and install updates automatically</Label>
                <span className="text-xs text-muted-foreground">An update downloads in the background and installs when you quit. When this is off, the app asks first.</span>
              </div>
            </div>
          </Section>

          <Section id="motion" title="Motion" hint={MAC ? 'Auto follows Reduce motion in the macOS settings' : 'Auto follows Animation effects in the Windows settings'}>
            <MotionSection />
          </Section>

          <Section id="presets" title="Presets" hint="Their keys apply them in order (Keybinds, Font preset 1 to 9)">
            <table className="w-full text-sm">
              <thead>
                <tr className="text-left text-muted-foreground">
                  {['Name', 'Font', 'Size', 'Colour', 'Highlight', 'B', 'I', 'U', ''].map((h, i) => <th key={i} className="p-1 font-medium">{h}</th>)}
                </tr>
              </thead>
              <tbody>
                {rows.map((r) => (
                  <tr key={r.key}>
                    <td className="p-1"><Input aria-label="Preset name" className="h-8 w-36" value={r.name} onChange={(e) => edit(r.key, { name: e.target.value })} /></td>
                    <td className="p-1"><Pick label="Font" value={r.fontFamily} onChange={(v) => edit(r.key, { fontFamily: v })} options={fontOptions('Default')} /></td>
                    <td className="p-1"><Pick label="Size" value={r.size} onChange={(v) => edit(r.key, { size: v })} options={sizeOptions} className="w-22" /></td>
                    <td className="p-1"><Pick label="Colour" value={r.color} onChange={(v) => edit(r.key, { color: v })} options={colorOptions} className="w-32" /></td>
                    <td className="p-1"><Pick label="Highlight" value={r.highlight} onChange={(v) => edit(r.key, { highlight: v })} options={highlightOptions} className="w-32" /></td>
                    {['bold', 'italic', 'underline'].map((k) => (
                      <td key={k} className="p-1">
                        <Checkbox aria-label={k[0].toUpperCase() + k.slice(1)} checked={r[k]} onCheckedChange={(v) => edit(r.key, { [k]: v === true })} />
                      </td>
                    ))}
                    <td className="p-1">
                      <IconButton size="regular" variant="destructive-ghost" label="Delete preset"
                        onClick={() => setRows((list) => list.filter((x) => x.key !== r.key))}><Trash2 /></IconButton>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <div>
              <Button type="button" variant="ghost" size="xs" onClick={() => setRows((list) => [...list, presetRow(BLANK)])}><Plus />Add preset</Button>
            </div>
          </Section>

          {show('tags') && <Section id="tags" title="Tags" hint="Draft status, in workflow order">
            <div className="grid gap-1">
              {tagRows.map((r, i) => (
                <div key={r.key} className="flex items-center gap-1">
                  <ColorSwatch title="Tag colour" value={r.color} alpha={false} onChange={(color) => editTag(r.key, { color })} />
                  <Input aria-label="Tag name" className="h-8 w-44" placeholder={`Tag ${i + 1}`} value={r.name} onChange={(e) => editTag(r.key, { name: e.target.value })} />
                  <IconButton size="regular" label="Move up" disabled={!i} onClick={() => moveTag(i, -1)}><ArrowUp /></IconButton>
                  <IconButton size="regular" label="Move down" disabled={i === tagRows.length - 1} onClick={() => moveTag(i, 1)}><ArrowDown /></IconButton>
                  <IconButton size="regular" variant="destructive-ghost" label="Delete tag" onClick={() => deleteTag(r, i)}><Trash2 /></IconButton>
                </div>
              ))}
            </div>
            <div>
              <Button type="button" variant="ghost" size="xs" onClick={() => setTagRows((list) => [...list, tagRow({ id: crypto.randomUUID(), name: '', color: '#a3a3a3' })])}>
                <Plus />Add tag
              </Button>
            </div>
            <div className={FIELDS}>
              <Label className="text-muted-foreground">New drafts get</Label>
              <Pick label="New drafts get" value={tagRows.some((r) => r.id === newTag) ? newTag : ''} onChange={setNewTag} className="w-44"
                options={[['', 'No tag'], ...tagRows.map((r, i) => [r.id, r.name.trim() || `Tag ${i + 1}`])]} />
            </div>
          </Section>}

          {show('dictation') && <Section id="dictation" title="Dictation" hint={`The mic button at the bottom right ${MAC ? 'starts' : 'opens'} it`}>
            {MAC ? <MacDictation /> : <DictationSection value={dictation} onChange={setDictation} />}
          </Section>}

          {show('assistant') && <Section id="assistant" title="Assistant" hint={withKey('The chat button', 'app.assistant')}>
            <AssistantSection value={assistant} onChange={setAssistant} />
          </Section>}

          {show('agents') && <Section id="agents" title="MCP">
            <AgentsSection enabled={agents} setEnabled={setAgents} port={agentPort} setPort={setAgentPort} />
          </Section>}

          {show('browser') && <Section id="browser" title="Browser" hint="The Browser page, and the pane a tab opens in over the editor, plans and flowcharts">
            <div className={FIELDS}>
              <Label className="text-muted-foreground">Unfocused opacity</Label>
              <div className="flex items-center gap-3">
                <Slider aria-label="Unfocused opacity" min={10} max={100} step={5} value={[idleOpacity]} onValueChange={([v]) => setIdleOpacity(v)} className="w-56" />
                <span className="w-10 text-sm tabular-nums">{idleOpacity}%</span>
              </div>
            </div>
            <div className="flex items-start gap-2">
              <Switch id="set-browser-notchfloor" className="mt-0.5" checked={notchFloor} onCheckedChange={setNotchFloor} />
              <div className="grid gap-0.5">
                <Label htmlFor="set-browser-notchfloor">Keep the pane's controls visible</Label>
                <span className="text-xs text-muted-foreground">An unfocused pane's top bar stays at 40% opacity or more.</span>
              </div>
            </div>
            <div className="flex items-start gap-2">
              <Switch id="set-browser-autotab" className="mt-0.5" checked={autoTab} onCheckedChange={setAutoTab} />
              <div className="grid gap-0.5">
                <Label htmlFor="set-browser-autotab">Open a tab on an empty Browser page</Label>
                <span className="text-xs text-muted-foreground">Going to the Browser page with no tabs open starts one on Google.</span>
              </div>
            </div>
          </Section>}

          {show('keybinds') && <Section id="keybinds" title="Keybinds" hint="Click a key to change it, + to add one. Warnings never stop a keybind from saving.">
            <KeybindsSection value={keybinds} onChange={setKeybinds} />
          </Section>}

          {show('integrations') && <Section id="integrations" title="Integrations">
            <IntegrationRows value={ints} onChange={setInts} />
          </Section>}

          {show('github') && <Section id="github" title="GitHub backup">
            <GitHubSection value={github} onChange={setGithub} setProblem={setGithubProblem} />
          </Section>}

          {shown.map((x) => show(x.id) && (
            <Section key={x.id} id={x.id} title={x.title} hint={x.hint}>
              <x.Section value={extra[x.id]} onChange={(v) => setExtra((e) => ({ ...e, [x.id]: v }))} />
            </Section>
          ))}
        </div>
      </div>
    </FormDialog>
  );
}
