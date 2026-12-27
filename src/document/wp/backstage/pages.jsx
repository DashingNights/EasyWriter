// The File pages (docs/plans/word/briefs/backstage.md): Home, New, Open, Info, Save a Copy, Export and Settings, mapped onto drafts
// (EasyWriter has drafts, not files). The shell (src/document/ribbon/Backstage.jsx) draws the navigation and the page title and
// passes {close, go}; go(id) opens another page.
import { useMemo, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { NativeSelect } from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { cn } from 'cn';
import { Clock, Copy, File, FilePlus, FileText, Folder, FolderInput, Lock, MessageSquareText, Pencil, Search, Shapes } from 'lucide-react';
import { createDraft, draftGroups, duplicateDraft, openDraft, renameDraft, threadLabel, toast, visibleDrafts } from '../../../app/actions.js';
import { InlineInput } from '../../../app/components/InlineInput.jsx';
import { MoveItems } from '../../../app/components/Sidebar.jsx';
import { Help, IconButton, Tip } from '../../../app/components/Tip.jsx';
import { getState, useStore } from '../../../app/store.js';
import { cleanTitle, TITLE_LIMIT } from '../../../doc-utils.mjs';
import { REASONS } from '../../../tooling/reasons.mjs';
import { commandOf, panelOf, run, useWordCtx } from '../../../tooling/registry.js';
import { newDocumentJson } from '../../defaults.mjs';
import { openBackstage } from '../../ribbon/Backstage.jsx';
import { fileName, plainText, webPage } from './exportText.mjs';
import { CATEGORIES, describe, engineFindings, foundIn, inspect } from './inspect.mjs';
import { byUpdated, filterDrafts, groupRecent } from './recent.mjs';
import { COMPAT_LABEL, COMPAT_MODES, compatShown, DOCUMENT_SWITCHES, settingsOff } from './settings.mjs';
import { TEMPLATES } from './templates.mjs';
import { browseWordFile, saveDocx, saveEncryptedDocx } from '../../docx/files.js';
import { ENCRYPT_HELP, EncryptCopyDialog } from './EncryptPasswordDialog.jsx';
import { openCanvasSession } from '../../../app/flows.js';
import { base64 } from '../../../tooling/base64.mjs';
import { areaOpens } from '../../../tooling/surface.js';

export const ACCEPT_ALL = 'review.tracking.accept.acceptAllChanges';
const FORMAT_ICONS = { document: FileText, 'forum-post': MessageSquareText, board: Shapes };
const KEYTIPS = '3456789ABCDEFGHIJKLMNOPQRSTUVWXZ';

/** The doc's inspector findings, with tracked changes counted only while the tracking package can accept them. */
export function findings(json) {
  const found = inspect(json);
  if (!commandOf(ACCEPT_ALL)) found.revisions = 0;
  return found;
}

/** Where draft `d` lives: its folder's name, else its project's label, else ''. */
function placeOf(d, settings) {
  const folder = (settings.folders ?? []).find((f) => f.id === settings.draftFolders?.[d.id]);
  if (folder) return folder.name;
  const thread = d.threadUrl && (settings.threads ?? []).find((t) => t.url === d.threadUrl);
  return thread ? threadLabel(thread) : '';
}

const when = (t) => {
  const d = new Date(t ?? 0);
  return d.toDateString() === new Date().toDateString() ? d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
    : d.toLocaleDateString([], { day: 'numeric', month: 'short', year: 'numeric' });
};

/** Opens draft `id` and closes the backstage, which gives the editor the focus. */
async function openFromBackstage(id) {
  if (getState().draft?.id !== id && !(await openDraft(id))) return;
  openBackstage(null);
}

/** Creates a Document from template `t` (null: blank) and opens it. Content only, so newDocumentJson's attrs stay. */
export async function createFrom(t) {
  const sect = newDocumentJson(getState().settings).attrs.sect;
  try {
    await createDraft({ format: 'document', title: t?.label, doc: t ? { content: t.build(sect) } : null });
  } catch (e) {
    return toast(e.message, true);
  }
  openBackstage(null);
}

const linkClass = 'text-sm text-primary hover:underline';
const Heading = ({ children }) => <h2 className="mb-3 text-sm leading-none font-semibold">{children}</h2>;

function SearchBox({ value, onChange, label = 'Search' }) {
  return (
    <label className="relative mb-3 block w-72">
      <Search className="absolute top-1/2 left-2 size-4 -translate-y-1/2 text-muted-foreground" />
      <Input type="search" aria-label={label} placeholder={label} value={value} onChange={(e) => onChange(e.target.value)} className="pl-8" />
    </label>
  );
}

function DraftRow({ d, settings }) {
  const Icon = FORMAT_ICONS[d.format] ?? File;
  const current = getState().draft?.id === d.id;
  return (
    <li>
      <button type="button" data-draft={d.id} onClick={() => openFromBackstage(d.id)}
        className={cn('flex w-full items-center gap-3 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent/60', current && 'bg-accent/40')}>
        <Icon className="size-5 shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1">
          <span className="block truncate">{d.title || 'Untitled'}</span>
          <span className="block truncate text-xs text-muted-foreground">{placeOf(d, settings)}</span>
        </span>
        <span className="shrink-0 text-xs text-muted-foreground">{when(d.updated)}</span>
      </button>
    </li>
  );
}

function Tile({ label, desc, id, keytip, onClick, blank }) {
  return (
    <button type="button" data-template={id} data-keytip={keytip} title={desc} onClick={onClick}
      className="flex w-36 flex-col items-center gap-2 rounded-md p-2 text-center text-sm hover:bg-accent/60">
      <span className="grid h-44 w-32 place-items-center border bg-white text-neutral-400 shadow-sm">
        {blank ? <FilePlus className="size-8" /> : <FileText className="size-8" />}
      </span>
      {label}
    </button>
  );
}

const templateTiles = (keytip = () => undefined) => [
  <Tile key="blank" blank label="Blank document" id="blank" keytip={keytip(0)} onClick={() => createFrom(null)} />,
  ...TEMPLATES.map((t, i) => (
    <Tile key={t.id} label={t.label} desc={t.desc} id={t.id} keytip={keytip(i + 1)} onClick={() => createFrom(t)} />
  )),
];

const greeting = (h = new Date().getHours()) => (h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening');

/** File > Home: a greeting, New with the first templates, and the recent drafts with a Search box. */
export function Home({ go }) {
  const drafts = useStore((s) => s.drafts);
  const settings = useStore((s) => s.settings);
  const [q, setQ] = useState('');
  const recent = filterDrafts(byUpdated(drafts), q, (d) => placeOf(d, settings));
  return (
    <div data-page="file.home">
      <p className="mb-6 text-xl font-light">{greeting()}</p>
      <div className="mb-2 flex items-baseline gap-4">
        <button type="button" data-link="new" data-keytip="Y 1" onClick={() => go('file.new')} className="text-lg font-light hover:underline">New</button>
      </div>
      <div className="mb-2 flex flex-wrap gap-2">{templateTiles((i) => `Y ${KEYTIPS[i]}`)}</div>
      <button type="button" data-feature="file.new.templates" data-keytip="Y 2" onClick={() => go('file.new')} className={cn(linkClass, 'mb-8')}>More templates</button>
      <Heading>Recent</Heading>
      <SearchBox value={q} onChange={setQ} />
      <ul data-recent="" className="max-w-3xl">{recent.slice(0, 12).map((d) => <DraftRow key={d.id} d={d} settings={settings} />)}</ul>
      {!recent.length && <p className="text-sm text-muted-foreground">No drafts match.</p>}
      <button type="button" data-link="more" onClick={() => go('file.open')} className={cn(linkClass, 'mt-3')}>More documents</button>
    </div>
  );
}

/** File > New: Blank document and our templates. */
export function New() {
  return <div data-page="file.new" className="flex flex-wrap gap-2">{templateTiles()}</div>;
}

const PLACES = [['recent', 'Recent'], ['folders', 'Folders']];

/** File > Open: every draft by date group, or the folders with their drafts, with a Search box. This PC and Browse need files. */
export function Open() {
  const drafts = useStore((s) => s.drafts);
  const settings = useStore((s) => s.settings);
  const [place, setPlace] = useState('recent');
  const [q, setQ] = useState('');
  const extra = (d) => placeOf(d, settings);
  const sections = place === 'recent'
    ? groupRecent(filterDrafts(drafts, q, extra))
    : (() => {
      const { groups, loose } = draftGroups(visibleDrafts());
      return [...groups.map((g) => ({ label: g.folder.name, drafts: g.drafts })), { label: 'Not in a folder', drafts: loose }]
        .map((s) => ({ ...s, drafts: filterDrafts(s.drafts, q, extra) })).filter((s) => s.drafts.length);
    })();
  return (
    <div data-page="file.open" className="flex gap-8">
      <ul className="flex w-44 shrink-0 flex-col gap-0.5 text-sm">
        {PLACES.map(([id, label]) => (
          <li key={id}>
            <button type="button" data-place={id} aria-current={place === id || undefined} onClick={() => setPlace(id)}
              className="flex w-full items-center gap-2 rounded-md px-2 py-2 text-left hover:bg-accent/60 aria-[current]:bg-accent">
              {id === 'recent' ? <FileText className="size-4" /> : <Folder className="size-4" />}{label}
            </button>
          </li>
        ))}
        {['This PC', 'Browse'].map((label) => (
          <li key={label}>
            <button type="button" data-feature={label === 'Browse' ? 'file.open.dialog' : undefined} title="Open a Word file (.docx or .doc) as a new Document"
              onClick={() => browseWordFile()} className="flex w-full items-center gap-2 rounded-md px-2 py-2 text-left hover:bg-accent/60">
              <Folder className="size-4" />{label}
            </button>
          </li>
        ))}
      </ul>
      <div className="min-w-0 max-w-3xl flex-1">
        <SearchBox value={q} onChange={setQ} />
        {sections.map((s) => (
          <section key={s.label} data-group={s.label} className="mb-4">
            <h3 className="mb-1 text-xs font-medium text-muted-foreground">{s.label}</h3>
            <ul>{s.drafts.map((d) => <DraftRow key={d.id} d={d} settings={settings} />)}</ul>
          </section>
        ))}
        {!sections.length && <p className="text-sm text-muted-foreground">No drafts match.</p>}
      </div>
    </div>
  );
}

const plainError = (e) => String(e?.message ?? e ?? 'The document refused the change').replace(/^[^:]*: /, '');

/** File > Info's heading: the draft's name with Rename, and under it one line with its place, Move and Duplicate. Rename turns the
 * name into a box: Enter and a press outside keep, Escape cancels it and leaves File open. Duplicate opens the copy. */
export function InfoHeader() {
  const draft = useStore((s) => s.draft);
  const settings = useStore((s) => s.settings);
  const background = useStore((s) => !!s.draft && s.worker?.draftId === s.draft.id);
  const [renaming, setRenaming] = useState(false);
  const saved = !!draft?.id;
  const why = saved ? null : 'Type something first, so the draft is saved.';
  const off = (button) => (why ? <Tip title={why}>{button}</Tip> : button);
  const rename = (text) => {
    setRenaming(false);
    if (text?.trim() && cleanTitle(text) !== draft.title) renameDraft(draft.id, text).catch((e) => toast(e.message, true));
  };
  const duplicate = async () => {
    openBackstage(null);
    try {
      await openDraft((await duplicateDraft(draft.id)).draftId);
    } catch (e) {
      toast(e.message, true);
    }
  };
  return (
    <div data-info-header="" className="flex min-w-0 flex-col gap-0.5">
      <div className="flex h-[26px] min-w-0 items-center gap-1">
        {renaming ? <InlineInput data-own-escape="" aria-label="Name" value={draft.title} maxLength={TITLE_LIMIT} className="w-96 text-sm" onDone={rename} /> : (
          <>
            <h2 className="truncate text-base leading-6 font-semibold">{(draft?.title || '').trim() || 'Untitled'}</h2>
            <IconButton label="Rename" data-feature="file.info.rename" disabled={!saved} onClick={() => setRenaming(true)}><Pencil /></IconButton>
          </>
        )}
      </div>
      <div data-info-line="" className="flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
        <span className="shrink-0">Saved as you type.</span>
        <span data-info-place="" className="flex min-w-0 items-center gap-1"><Folder className="size-3 shrink-0" /><span className="truncate">{(draft && placeOf(draft, settings)) || 'Not in a folder'}</span></span>
        {off(
          <DropdownMenu modal={false}>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="xs" data-feature="file.info.move" disabled={!saved}><FolderInput />Move</Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" className="max-h-[60vh] max-w-72 overflow-auto">
              {saved && <MoveItems d={draft} folderId={settings.draftFolders?.[draft.id]} folders={settings.folders ?? []} threads={settings.threads ?? []} background={background} />}
            </DropdownMenuContent>
          </DropdownMenu>,
        )}
        {off(<Button variant="ghost" size="xs" data-feature="file.info.duplicate" disabled={!saved} onClick={duplicate}><Copy />Duplicate</Button>)}
      </div>
    </div>
  );
}

/** One card of the Info page: an icon, the label and what it does, and the control at its right. */
function InfoCard({ id, label, icon: Icon, text, control, children }) {
  return (
    <section data-info={id} className="flex items-center gap-3 rounded-md border p-3">
      <Icon className="size-4 shrink-0 text-muted-foreground" />
      <div className="min-w-0 flex-1">
        <h3 className="text-sm font-medium">{label}</h3>
        <p className="text-xs text-muted-foreground">{text}</p>
        {children}
      </div>
      {control}
    </section>
  );
}

const ACCESSIBILITY = 'review.accessibility.checkAccessibility';

/** File > Info: Protect Document, Check for Issues, Version History and Manage Document as cards, and Properties on the right. */
export function Info({ close, go }) {
  const ctx = useWordCtx();
  const doc = ctx.ed?.state.doc;
  const dom = useMemo(() => (!ctx.engine && doc ? findings(doc.toJSON()) : null), [doc, ctx.engine]);
  // A canvas draft: the engine's findings (backstage/inspect.mjs engineFindings).
  const found = ctx.engine ? engineFindings(ctx.read('file.inspectFindings', {})?.found) : dom;
  const hits = found ? CATEGORIES.filter((c) => foundIn(found, c.id)).map((c) => describe(found, c.id)) : [];
  const Properties = panelOf('file.info.properties');
  const Protect = panelOf('file.info.protectDocument');
  const history = commandOf('file.info.versionHistory');
  return (
    <div data-page="file.info" className="flex gap-6">
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <InfoCard id="file.info.protectDocument" label="Protect Document" icon={Lock}
          text={commandOf('file.info.protectDocument')?.desc?.(ctx) ?? 'Choose what changes others can make to this document.'}
          control={Protect && <Protect ctx={ctx} close={close} go={go} />} />
        <InfoCard id="file.info.inspectDocument" label="Check for Issues" icon={Search}
          text={hits.length ? 'Before you share this document, note that it holds the following.' : 'Find comments, tracked changes, hidden text and personal information before you share.'}
          control={(
            <DropdownMenu modal={false}>
              <DropdownMenuTrigger asChild><Button variant="outline" size="xs">Inspect</Button></DropdownMenuTrigger>
              <DropdownMenuContent align="start">
                <DropdownMenuItem data-item="file.info.inspectDocument" onSelect={() => run('file.info.inspectDocument')}>Inspect Document</DropdownMenuItem>
                <DropdownMenuItem data-item={ACCESSIBILITY} disabled={!commandOf(ACCESSIBILITY)} onSelect={() => { close(); run(ACCESSIBILITY); }}>Check Accessibility</DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          )}>
          {hits.length > 0 && <ul data-findings="" className="mt-1 list-disc pl-4 text-xs text-muted-foreground">{hits.map((h) => <li key={h}>{h}</li>)}</ul>}
        </InfoCard>
        <InfoCard id="file.info.versionHistory" label="Version History" icon={Clock} text="See and restore earlier versions of this draft."
          control={<Button variant="outline" size="xs" data-feature="file.info.versionHistory" disabled={!history} onClick={() => run('file.info.versionHistory')}>Open</Button>} />
        <InfoCard id="file.info.manageDocument" label="Manage Document" icon={Folder} text="EasyWriter saves every change as you type, so there is nothing to recover." />
      </div>
      <aside data-feature="file.info.properties" className="w-72 shrink-0 text-sm">
        <h3 className="mb-2 text-xs font-medium text-muted-foreground">Properties</h3>
        {Properties ? <Properties ctx={ctx} /> : <p className="text-muted-foreground">{REASONS.engine}</p>}
      </aside>
    </div>
  );
}
Info.Header = InfoHeader;

/** The file types File > Export writes besides PDF: [the type, its name, what it is for, why the DOM editor cannot write it]. Word's
 * own type is on Save a Copy. */
const EXPORT_TYPES = [
  ['html', 'Web Page (*.htm)', 'The text and its formatting as one web page.'],
  ['txt', 'Plain Text (*.txt)', 'The words alone.'],
  ['odt', 'OpenDocument Text (*.odt)', 'For LibreOffice and other editors.', REASONS.docx],
  ['rtf', 'Rich Text Format (*.rtf)', 'For older word processors.', REASONS.docx],
  ['md', 'Markdown (*.md)', 'The words with Markdown for headings, lists and emphasis.', 'Markdown files are written from canvas drafts only.'],
];

/** The files a canvas draft's engine writes (its save(kind), stage2b.md R10): format → [extensions, the Save dialog's filter name]. */
const ENGINE_FILES = { html: [['htm', 'html'], 'Web Page'], txt: [['txt'], 'Plain Text'], docx: [['docx'], 'Word Document'],
  odt: [['odt'], 'OpenDocument Text'], rtf: [['rtf'], 'Rich Text Format'], md: [['md'], 'Markdown'] };

/** Saves the open draft as a file of `format` (EXPORT_TYPES, 'docx' or 'pdf') through the system Save dialog. */
export async function saveFileAs(format) {
  const { draft, editor } = getState();
  const canvas = areaOpens(getState());
  if (!editor && !canvas) return false;
  if (format === 'pdf') return run('file.export.pdf');
  const name = draft?.title || 'Untitled';
  if (canvas) {
    const session = openCanvasSession(); // its session, not the hidden DOM editor under it, holds the text
    if (!session) return toast('The draft is still opening in the canvas engine. Try again once it shows.', true);
    try {
      if (format === 'docx') return await saveDocx(name, session);
      const [extensions, filter] = ENGINE_FILES[format];
      const bytes = await session.save(format);
      return await window.api.word.saveFile({ name: fileName(name, extensions[0]), data: base64(bytes), filters: [{ name: filter, extensions }], as: 'base64' });
    } catch (e) {
      return toast(`Could not save the file: ${e.message || e}`, true);
    } finally {
      session.release();
    }
  }
  if (format === 'docx') return saveDocx(name);
  const file = format === 'html'
    ? { name: fileName(name, 'htm'), data: webPage(name, editor.getHTML()), filters: [{ name: 'Web Page', extensions: ['htm', 'html'] }] }
    : { name: fileName(name, 'txt'), data: plainText(editor.getJSON()), filters: [{ name: 'Plain Text', extensions: ['txt'] }] };
  return window.api.word.saveFile({ ...file, as: 'text' });
}

/** Saves an encrypted Word copy with `password` → why it was refused, or null. */
async function saveEncrypted(password) {
  const session = openCanvasSession();
  if (!session) return 'The draft is still opening in the canvas engine.';
  try {
    await saveEncryptedDocx(getState().draft?.title || 'Untitled', session, password);
    return null;
  } catch (e) {
    return plainError(e);
  } finally {
    session.release();
  }
}

/** File > Save a Copy: the draft as a Word file on this computer, with a password when the box is ticked. */
export function SaveAs() {
  const canvas = useStore(areaOpens);
  const [encrypt, setEncrypt] = useState(() => canvas && !!getState().word?.encrypt);
  const [asking, setAsking] = useState(false);
  const box = <Checkbox checked={encrypt} disabled={!canvas} onCheckedChange={(v) => setEncrypt(v === true)} />;
  return (
    <div data-page="file.saveAs" className="flex max-w-xl flex-col gap-3 text-sm">
      <div className="flex items-center gap-1.5">
        <label data-encrypt="" className="flex items-center gap-1.5">
          {canvas ? box : <Tip title={REASONS.engine}>{box}</Tip>}Encrypt with password
        </label>
        <Help>{ENCRYPT_HELP}</Help>
      </div>
      <div className="flex w-full flex-col items-start gap-2 rounded-md border p-3">
        <span className="font-medium">Word Document (*.docx)</span>
        <span className="text-muted-foreground">Saves a copy to this computer that Word can open and edit.</span>
        <Button variant="outline" size="xs" data-feature="file.saveAs.save" onClick={() => (encrypt ? setAsking(true) : saveFileAs('docx'))}>Save</Button>
      </div>
      <EncryptCopyDialog open={asking} action="Save" onClose={() => setAsking(false)} onEncrypt={saveEncrypted} />
    </div>
  );
}

function ExportCard({ id, label, line, off, onClick }) {
  const card = (
    <button type="button" data-export={id} aria-disabled={!!off || undefined} onClick={() => !off && onClick()}
      className="flex w-full flex-col items-start rounded-md border p-3 text-left text-sm hover:bg-accent/60 aria-disabled:opacity-50 aria-disabled:hover:bg-transparent">
      <span className="font-medium">{label}</span>
      <span className="text-muted-foreground">{line}</span>
    </button>
  );
  return off ? <Tip title={off} wrap="w-full">{card}</Tip> : card;
}

/** File > Export: Create PDF Document, then Change File Type with the other files the draft can be written as. */
export function Export() {
  const canvas = useStore(areaOpens);
  return (
    <div data-page="file.export" className="flex max-w-xl flex-col gap-3 text-sm">
      <ExportCard id="pdf" label="Create PDF Document" line="Save the document as a PDF that keeps its layout." off={commandOf('file.export.pdf') ? null : REASONS.pending}
        onClick={() => saveFileAs('pdf')} />
      <h2 className="mt-2 text-sm font-semibold">Change File Type</h2>
      {EXPORT_TYPES.map(([id, label, line, why]) => <ExportCard key={id} id={id} label={label} line={line} off={canvas ? null : why} onClick={() => saveFileAs(id)} />)}
    </div>
  );
}

function SettingsRow({ id, label, off, children }) {
  return (
    <div data-setting={id} data-reason={off ?? undefined} className="flex min-h-7 items-center justify-between gap-4">
      <Label htmlFor={`file-settings-${id}`} className="font-normal">{label}</Label>
      {off ? <Tip title={off}>{children}</Tip> : children}
    </div>
  );
}

/** File > Settings: the document's own proofing and compatibility settings, each change one undo step of the document. */
export function FileSettings() {
  const ctx = useWordCtx();
  const value = ctx.engine ? ctx.read('file.documentSettings', {}) : null;
  if (!ctx.engine) return <p className="text-sm text-muted-foreground">The canvas engine has not opened this draft, so its settings do not show.</p>;
  if (!value) return null;
  const off = settingsOff(value, ctx.stateOf('file.setDocumentSetting'));
  const set = async (name, v) => {
    const r = await ctx.engine.exec('file.setDocumentSetting', { name, value: v });
    if (r?.ok === false) toast(plainError(r.error), true);
  };
  const row = ([name, label]) => (
    <SettingsRow key={name} id={name} label={label} off={off}>
      <Switch id={`file-settings-${name}`} checked={!!value[name]} disabled={!!off} onCheckedChange={(on) => set(name, on)} />
    </SettingsRow>
  );
  return (
    <div data-page="file.settings" className="flex max-w-xl flex-col gap-6 text-sm">
      <div className="flex flex-col gap-3">
        <h3 className="text-sm font-semibold">Proofing</h3>
        {DOCUMENT_SWITCHES.slice(0, 2).map(row)}
      </div>
      <div className="flex flex-col gap-3">
        <h3 className="text-sm font-semibold">Compatibility</h3>
        <SettingsRow id="compatibilityMode" label={COMPAT_LABEL} off={off}>
          <NativeSelect id="file-settings-compatibilityMode" size="xs" options={COMPAT_MODES} disabled={!!off} value={String(compatShown(value.compatibilityMode))}
            onChange={(e) => set('compatibilityMode', Number(e.target.value))} />
        </SettingsRow>
        {DOCUMENT_SWITCHES.slice(2).map(row)}
      </div>
    </div>
  );
}
