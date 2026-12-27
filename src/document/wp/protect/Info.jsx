// File > Info > Protect Document (the menu backstage's Info page draws on its card, _gaps-tracking.md G10) and the bar under the ribbon
// while the document is marked as final or open read-only, with Edit Anyway.
import { Check } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { confirmDialog } from '../../../app/actions.js';
import { Tip } from '../../../app/components/Tip.jsx';
import { both } from '../../../tooling/engine-provider.mjs';
import { REASONS } from '../../../tooling/reasons.mjs';
import { useWordCtx } from '../../../tooling/registry.js';
import { enforced, finalOf, protectionOf, sessionOf, setFinal, setSession, setWriteProtection, writeProtected } from './act.js';

/** The Protect Document card's status line on the Info page; on a canvas draft from file.info (stage2.md G32). */
export function protectDesc(ctx) {
  if (ctx.engine) {
    const info = ctx.read('file.info', {});
    if (info?.final) return 'This document is marked as final to discourage editing.';
    if (info?.trackingLocked) return 'Track Changes is locked on for everyone who edits this document.';
    if (info?.protection) return info.protection === 'readOnly' ? 'This document is protected from changes.' : 'Some types of changes are restricted in this document.';
    return 'Anyone can open, copy and change any part of this document.';
  }
  const ed = ctx.ed;
  if (finalOf(ed)) return 'This document is marked as final to discourage editing.';
  if (enforced(ed)) return protectionOf(ed).edit === 'readOnly' ? 'This document is protected from changes.' : 'Some types of changes are restricted in this document.';
  if (writeProtected(ed)) return 'This document asks to be opened read-only.';
  return 'Anyone can open, copy and change any part of this document.';
}

/** Runs `mark` after the user confirms Mark as Final, so both editors ask the same question. */
async function confirmFinal(mark) {
  const yes = await confirmDialog({ title: 'Mark as final?', description: 'The document will open read-only until someone chooses Edit Anyway.',
    confirmText: 'Mark as Final' });
  if (yes) await mark();
}

/** Mark as Final after the user confirms. */
export function markFinal(ed) {
  return confirmFinal(() => setFinal(ed, true));
}

const NOT_KEPT = 'Canvas drafts do not keep this setting yet.';

/** The Protect button of File > Info's Protect Document card with its menu ({ctx, close, go}), on a canvas draft too. Encrypt with
 * Password opens Save a Copy with its box ticked, since the draft itself has no password; Restrict Editing's pane is beside the page,
 * so it closes File. */
export const ProtectDocumentPanel = both(function ProtectDocumentPanel({ ctx, close, go }) {
  const { engine, ed } = ctx;
  if (!engine && !ed) return null;
  const readOnly = !engine && writeProtected(ed);
  const items = [
    { id: 'readOnly', label: 'Always Open Read-Only', checked: readOnly, reason: engine && NOT_KEPT, run: () => setWriteProtection(ed, !readOnly) },
    { id: 'encrypt', label: 'Encrypt with Password...', reason: !engine && REASONS.engine, run: () => go('file.saveAs', { encrypt: true }) },
    { id: 'restrict', label: 'Restrict Editing', run: () => { close(); ctx.pane('restrictEditing', true); } },
    { id: 'signature', label: 'Add a Digital Signature', reason: REASONS.signature },
    { id: 'final', label: 'Mark as Final', run: () => (engine ? confirmFinal(() => engine.exec('file.markAsFinal', { value: true })) : markFinal(ed)) },
  ];
  return (
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger asChild><Button variant="outline" size="xs">Protect</Button></DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-64" data-feature="file.info.protectDocument.menu" data-canvas={engine ? '' : undefined}>
        {items.map(({ id, label, checked, reason, run }) => {
          const item = (
            <DropdownMenuItem key={id} data-protect-item={id} disabled={!!reason} onSelect={run}>
              <span className="flex-1">{label}</span>{checked && <Check />}
            </DropdownMenuItem>
          );
          // A disabled item takes no pointer, so its reason sits on a wrapper, as the ribbon's menus do.
          return reason ? <Tip key={id} title={reason} side="right" wrap="w-full">{item}</Tip> : item;
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  );
});

/** The bar on a canvas draft while it is marked as final: Edit Anyway removes the mark (file.markAsFinal). */
function CanvasFinalBar({ ctx }) {
  const session = ctx.engine;
  if (!ctx.stateOf('file.markAsFinal')?.checked) return null;
  return (
    <div data-protect-bar="final" data-canvas="" className="flex items-center gap-3 border-b bg-amber-100 px-3 py-1 text-xs text-amber-950 dark:bg-amber-900/40 dark:text-amber-100">
      <span className="font-medium">Marked as final</span>
      <span className="min-w-0 flex-1 truncate">An author marked this document as final to discourage editing.</span>
      <Button size="xs" variant="outline" data-protect="editAnyway" onClick={() => session.exec('file.markAsFinal', { value: false })}>Edit Anyway</Button>
    </div>
  );
}

/** The bar under the ribbon while the document is marked as final or open read-only. */
export function FinalBar() {
  const ctx = useWordCtx();
  if (ctx.engine) return <CanvasFinalBar ctx={ctx} />;
  const ed = ctx.ed;
  const final = finalOf(ed);
  const session = sessionOf(ed).session;
  if (!ed || (!final && !session)) return null;
  const editAnyway = () => {
    if (final) setFinal(ed, false);
    if (session) setSession(ed, { session: false });
  };
  return (
    <div data-protect-bar={final ? 'final' : 'readOnly'} className="flex items-center gap-3 border-b bg-amber-100 px-3 py-1 text-xs text-amber-950 dark:bg-amber-900/40 dark:text-amber-100">
      <span className="font-medium">{final ? 'Marked as final' : 'Read-only'}</span>
      <span className="min-w-0 flex-1 truncate">{final ? 'An author marked this document as final to discourage editing.' : 'This document is open read-only.'}</span>
      <Button size="xs" variant="outline" data-protect="editAnyway" onClick={editAnyway}>Edit Anyway</Button>
    </div>
  );
}
