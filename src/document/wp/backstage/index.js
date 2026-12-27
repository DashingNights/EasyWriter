// Work package backstage (docs/plans/word/plan.md §3 backstage; briefs/backstage.md): the File pages mapped onto drafts,
// the Document Inspector, the document's own settings, and Word's window keys Ctrl+O, F12 and Ctrl+W. Word's Open, Save As and Close act on files; here they
// act on drafts (recorded deviations): Open lists drafts, Save a Copy writes a Word file, Close opens the most recently updated other
// draft because EasyWriter always shows one. F12 opens the Save a Copy page where Word opens the system Save dialog.
import { Lock, Settings2, SpellCheck } from 'lucide-react';
import { getState } from '../../../app/store.js';
import { openDraft, saveNow, toast } from '../../../app/actions.js';
import { openBackstage } from '../../ribbon/Backstage.jsx';
import { Inspector } from './Inspector.jsx';
import { Export, FileSettings, Home, Info, New, Open, SaveAs } from './pages.jsx';
import { byUpdated } from './recent.mjs';
import { COMPAT_LABEL, DOCUMENT_SWITCHES } from './settings.mjs';
import { browseWordFile, saveDocx } from '../../docx/files.js';

const page = (id, meta) => ({ run: () => openBackstage(id), ...(meta && { meta: { group: 'File', ...meta } }) });
/** A File > Settings switch: a canvas draft runs its row (canvas/rows/review.mjs); this holds its tool search entry. */
const documentSwitch = ([name, label], i) => [`file.settings.${name}`, {
  run: () => openBackstage('file.settings'),
  meta: { label, group: 'File', icon: i < 2 ? SpellCheck : Settings2, toggle: true, keywords: ['file settings', 'document settings', i < 2 ? 'proofing' : 'compatibility'] },
}];

/** Close (Ctrl+W, Ctrl+F4): saves, then opens the most recently updated other draft; with none, a toast and nothing more. */
async function closeDraft() {
  const { draft, drafts } = getState();
  if (!(await saveNow())) return false;
  const next = byUpdated(drafts).find((d) => d.id !== draft?.id);
  if (!next) {
    toast('There is no other draft to switch to.');
    return false;
  }
  if (!(await openDraft(next.id))) return false;
  getState().editor?.commands.focus();
  return true;
}

export default {
  id: 'backstage',
  backstage: { 'file.home': Home, 'file.new': New, 'file.open': Open, 'file.info': Info, 'file.saveAs': SaveAs, 'file.export': Export,
    'file.settings': FileSettings },
  dialogs: { documentInspector: Inspector },
  // file.new stays base's command: Ctrl+N keeps the New draft dialog (plan.md §1.13).
  commands: {
    'file.home': page('file.home'),
    'file.open': page('file.open'),
    'file.info': page('file.info'),
    'file.saveAs': page('file.saveAs'),
    'file.saveAs.saveAsCopy': page('file.saveAs'),
    'file.saveAs.encrypt': {
      run: () => openBackstage('file.saveAs', { encrypt: true }),
      meta: { label: 'Save a copy with a password', group: 'File', icon: Lock, keywords: ['encrypt', 'encrypt with password', 'password', 'protect document'] },
    },
    'file.export': page('file.export'),
    'file.settings': page('file.settings', { label: 'File settings', icon: Settings2, keywords: ['document settings', 'proofing', 'compatibility', 'this document'] }),
    'file.settings.compatibilityMode': page('file.settings', { label: COMPAT_LABEL, icon: Settings2, keywords: ['compatibility mode', 'Word 2010', 'Word 2007', 'Word 2003', 'layout'] }),
    ...Object.fromEntries(DOCUMENT_SWITCHES.map(documentSwitch)),
    'view.sharePoint.properties': page('file.settings'),
    'file.info.inspectDocument': { run: (ctx) => ctx.dialog('documentInspector') },
    'file.close': { run: () => closeDraft() },
    // Word files (src/document/docx): Open's Browse and Ctrl+F12 open one as a new Document; Change File Type saves a .docx.
    'file.open.dialog': { run: () => browseWordFile() },
    'window.openDialog': { run: () => browseWordFile() },
    'file.export.changeFileType': { run: () => saveDocx(getState().draft?.title) },
  },
  implements: ['file.back', 'file.new.templates', 'file.info.manageDocument', 'window.saveAsKey', 'window.closeWindow', 'window.newDocument'],
};
