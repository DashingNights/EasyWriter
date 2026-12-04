// Floating Exit Focus island in Focus view (ported from Superamazing ui-word/src/tabs/view/focus.rs).
import { Minimize2 } from 'lucide-react';
import { IconButton } from '../../../app/components/Tip.jsx';
import { keepFocus } from '../../../app/components/Toolbar.jsx';
import { useStore } from '../../../app/store.js';
import { run } from '../../../tooling/registry.js';
import { ISLAND, SMALL_ISLAND } from '../../../tooling/ribbon/place.mjs';

export function FocusIsland() {
  const on = useStore((s) => s.view.type === 'editor' && s.draft?.format === 'document' && s.word?.view === 'focus');
  if (!on) return null;
  return (
    <div data-focus-island="" className={`absolute top-[9.75px] right-[9.75px] z-islands ${ISLAND} ${SMALL_ISLAND}`}>
      <IconButton label="Exit Focus" data-feature="view.immersive.exitFocus" onMouseDown={keepFocus}
        onClick={() => run('view.immersive.focus')}>
        <Minimize2 className="size-4" />
      </IconButton>
    </div>
  );
}
