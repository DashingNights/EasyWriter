// The box a new comment's keys wait in while the engine makes the comment and until its own box opens (CanvasCards.jsx TextBox).
// New Comment used to leave the focus on the page for that moment, so what was typed at once went into the document. This box takes
// the focus in the command's own task, unseen, and the comment's box takes over its text and then the focus.

const BACK = 20; // times the focus is taken back from what moved it without a press (a closing menu gives it to the page)
const GIVE_UP = 5000; // ms after which a box nothing took over lets go of the keyboard

/** The waiting box, focused → {el, cancelled, left, give(box, then), remove()}. `onCancel()` hears Escape, Ctrl+Z on an empty box, and a
 * press elsewhere with nothing typed; `onGiveUp()` that no box came. With something typed a press elsewhere sets `left`: the comment's
 * box opens with the text and leaves the focus where it went. */
export function holdKeys({ onCancel, onGiveUp }) {
  const el = document.createElement('div');
  el.contentEditable = 'true';
  el.className = 'sr-only';
  el.dataset.commentHeld = '';
  el.setAttribute('role', 'textbox');
  el.setAttribute('aria-label', 'Comment');
  Object.assign(el.style, { position: 'fixed', left: 0, top: 0 });
  let composing = false;
  let pressed = false;
  let back = 0;
  let wait = null; // what runs once an open composition has ended
  const empty = () => !el.textContent.trim();
  const press = (e) => { pressed ||= !el.contains(e.target); };
  const held = {
    el,
    cancelled: false,
    left: false,
    /** Moves the text into `box` and calls then(), once an open composition has ended: the input method would lose it. */
    give(box, then) {
      const move = () => {
        if (!el.isConnected || !box.isConnected) return;
        if (el.textContent) box.innerHTML = el.innerHTML;
        held.remove();
        then();
      };
      if (composing) wait = move;
      else move();
    },
    remove() {
      clearTimeout(timer);
      window.removeEventListener('pointerdown', press, true);
      el.remove();
    },
  };
  const cancel = () => {
    held.cancelled = true;
    held.remove();
    onCancel();
  };
  const timer = setTimeout(() => el.isConnected && onGiveUp(), GIVE_UP);
  for (const t of ['keyup', 'keypress', 'beforeinput', 'input', 'copy', 'cut']) el.addEventListener(t, (e) => e.stopPropagation());
  el.addEventListener('keydown', (e) => {
    e.stopPropagation(); // the app's keys stay out of it, as of the comment's own box
    if (e.isComposing) return;
    const undo = e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 'z';
    if (e.key === 'Tab' || (e.key === 'Enter' && e.ctrlKey)) e.preventDefault();
    else if (e.key === 'Escape' || (undo && empty())) {
      e.preventDefault();
      cancel();
    }
  });
  el.addEventListener('paste', (e) => {
    e.stopPropagation();
    e.preventDefault();
    document.execCommand('insertText', false, e.clipboardData.getData('text/plain'));
  });
  el.addEventListener('compositionstart', () => { composing = true; });
  el.addEventListener('compositionend', () => {
    composing = false;
    if (wait) setTimeout(wait); // the last input event comes after this one
  });
  el.addEventListener('blur', () => setTimeout(() => {
    if (!el.isConnected || !document.hasFocus() || document.activeElement === el) return;
    if (!pressed) {
      if (back++ < BACK) el.focus({ preventScroll: true });
    } else if (empty()) cancel();
    else held.left = true;
  }));
  window.addEventListener('pointerdown', press, true);
  document.body.append(el);
  el.focus({ preventScroll: true });
  return held;
}
