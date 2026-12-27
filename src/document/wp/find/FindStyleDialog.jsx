import { useEffect, useMemo, useState } from 'react';
import { NativeListBox } from '@/components/ui/select';
import { useWordCtx } from '../../../tooling/registry.js';
import { WordDialog } from '../../../tooling/kit/WordDialog.jsx';
import { styleItems } from './styleItems.mjs';

export { styleItems };

const FALLBACK_STYLES = {
  styles: [
    { id: 'Normal', name: 'Normal', type: 'paragraph' },
    { id: 'Heading1', name: 'Heading 1', type: 'paragraph' },
    { id: 'Heading2', name: 'Heading 2', type: 'paragraph' },
    { id: 'Heading3', name: 'Heading 3', type: 'paragraph' },
  ],
};

/** Find and Replace Style picker dialog (`findStyle`) → {style: its id, styleName}. */
export function FindStyleDialog({ side = 'find', value = '', onClose }) {
  const ctx = useWordCtx();
  const [sheet, setSheet] = useState(null);
  const [picked, setPicked] = useState(value);

  useEffect(() => {
    let live = true;
    if (ctx.engine?.query) {
      Promise.resolve(ctx.engine.query('styles.get', {})).then((r) => {
        if (live) setSheet(r?.ok ? r.value : FALLBACK_STYLES);
      }, () => live && setSheet(FALLBACK_STYLES));
      return () => { live = false; };
    }
    setSheet(ctx.state?.doc?.attrs?.styles ?? FALLBACK_STYLES);
    return undefined;
  }, [ctx.engine, ctx.state]);

  const items = useMemo(() => styleItems(sheet), [sheet]);
  const shown = picked || items[0]?.value || '';
  const isReplace = side === 'replace';

  return (
    <WordDialog id="findStyle" title={isReplace ? 'Replace Style' : 'Find Style'} size="sm"
      validate={() => (shown ? null : 'Pick a style.')} result={() => ({ style: shown, styleName: items.find((it) => it.value === shown)?.label ?? shown })} onClose={onClose}>
      <div data-find-style={side} className="flex flex-col gap-1">
        <label htmlFor="find-style-list" className="text-xs">{isReplace ? 'Replace with style:' : 'Find what style:'}</label>
        <NativeListBox id="find-style-list" size={10} value={shown}
          options={items.map((it) => [it.value, it.label])}
          onChange={(e) => setPicked(e.target.value)} />
      </div>
    </WordDialog>
  );
}
