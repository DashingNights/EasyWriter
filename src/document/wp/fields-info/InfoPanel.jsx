// File > Info's Properties column (panel 'file.info.properties', drawn by backstage's Info page): the properties the user types with
// Apply, one undo step for all of them, then the draft's facts, and Advanced Properties. On a canvas draft the engine holds them
// (file.info and file.properties), on the DOM editor doc.attrs.props.
import { useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useStore } from '../../../app/store.js';
import { both } from '../../../tooling/engine-provider.mjs';
import { run, useWordCtx } from '../../../tooling/registry.js';
import { docInfo, writeProps } from './info.js';

// [the name file.properties takes, the name a document's core properties hold it under, the label], in Word's order.
const FIELDS = [['title', 'title', 'Title'], ['subject', 'subject', 'Subject'], ['author', 'creator', 'Author'], ['keywords', 'keywords', 'Keywords'],
  ['comments', 'description', 'Comments'], ['category', 'category', 'Category']];

const when = (t) => (t ? new Date(t).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' }) : '');

export const InfoPropertiesPanel = both(function InfoPropertiesPanel() {
  const ctx = useWordCtx();
  const draft = useStore((s) => s.draft);
  const { engine, ed } = ctx;
  const [answer, setAnswer] = useState(null); // file.info of a canvas draft
  const [typed, setTyped] = useState({}); // what the user changed and has not applied: kept when the answer comes later
  const [error, setError] = useState(null);
  const load = () => engine?.query('file.info', {}).then((r) => setAnswer(r?.ok ? r.value : null), () => {});
  useEffect(() => { load(); }, [engine]);
  if (!engine && !ed) return null;
  const dom = engine ? null : docInfo(ed);
  const core = (engine ? answer?.properties : { ...dom.props.core, creator: dom.props.core?.creator ?? dom.user }) ?? {};
  const changed = FIELDS.filter(([name, key]) => typed[name] !== undefined && typed[name] !== (core[key] ?? ''));

  const apply = async () => {
    if (!changed.length) return;
    if (engine) {
      const r = await engine.exec('file.properties', Object.fromEntries(changed.map(([name]) => [name, typed[name]])));
      if (!r?.ok) return setError(String(r?.error ?? 'The properties were not saved.').replace(/^[^:]*: /, ''));
      await load();
    } else writeProps(ed, { core: Object.fromEntries(changed.map(([name, key]) => [key, typed[name].trim() || null])) }, { patch: true });
    setError(null);
    setTyped({});
  };
  const advanced = async () => {
    await run('file.info.properties');
    load();
  };
  const facts = [
    ['Pages', engine ? answer?.pages : dom.pages], ['Words', engine ? answer?.words : dom.words], ['Created', when(draft?.created)], ['Last modified', when(draft?.updated)],
    ['Last modified by', engine ? core.lastModifiedBy : dom.savedBy],
  ].filter(([, v]) => v != null && v !== '');
  return (
    <form data-info-properties="" className="flex flex-col gap-2 text-sm" onSubmit={(e) => { e.preventDefault(); apply(); }}>
      {FIELDS.map(([name, key, label]) => (
        <div key={name} className="flex flex-col gap-1">
          <Label htmlFor={`property-${name}`} className="text-xs">{label}</Label>
          <Input id={`property-${name}`} size="xs" value={typed[name] ?? core[key] ?? ''} onChange={(e) => setTyped({ ...typed, [name]: e.target.value })} />
        </div>
      ))}
      {error && <p role="alert" className="text-xs text-destructive">{error}</p>}
      <div className="mt-1 flex gap-1">
        <Button type="submit" variant="outline" size="xs" data-feature="file.info.applyProperties" disabled={!changed.length}>Apply</Button>
        <Button type="button" variant="ghost" size="xs" onClick={advanced}>Advanced Properties...</Button>
      </div>
      <dl data-info-facts="" className="mt-2 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-xs">
        {facts.map(([label, v]) => [<dt key={label} className="text-muted-foreground">{label}</dt>, <dd key={`${label} value`} className="truncate">{v}</dd>])}
      </dl>
    </form>
  );
});
