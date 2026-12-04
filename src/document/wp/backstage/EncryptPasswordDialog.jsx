import { useEffect, useState, useSyncExternalStore } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Help } from '../../../app/components/Tip.jsx';
import { checkPassword, DO_NOT_MATCH, ENCRYPT_HELP, ENTER_A_PASSWORD } from './passwordCheck.mjs';

export { checkPassword, DO_NOT_MATCH, ENCRYPT_HELP, ENTER_A_PASSWORD };

function PasswordBox({ id, label, value, message, autoFocus = false, help = null, onChange }) {
  const line = `${id}-message`;
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-1.5">
        <Label htmlFor={id}>{label}</Label>
        {help && <Help>{help}</Help>}
      </div>
      <Input id={id} type="password" autoComplete="new-password" value={value} autoFocus={autoFocus}
        aria-invalid={!!message || undefined} aria-describedby={line} onChange={(e) => onChange(e.target.value)} />
      <p id={line} role="alert" className="min-h-4 text-xs text-destructive">{message ?? ''}</p>
    </div>
  );
}

/** Modal dialog to encrypt an exported Word document copy with a user-supplied password. */
export function EncryptCopyDialog({ open, action = 'Save', onClose, onEncrypt }) {
  const [password, setPassword] = useState('');
  const [again, setAgain] = useState('');
  const [marked, setMarked] = useState(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) {
      setPassword('');
      setAgain('');
      setMarked(null);
      setBusy(false);
    }
  }, [open]);

  if (!open) return null;
  const msg = (field) => (marked?.field === field ? marked.message : null);
  const submit = async (e) => {
    e.preventDefault();
    if (busy) return;
    const err = checkPassword(password, again);
    if (err) {
      setMarked(err);
      return;
    }
    setBusy(true);
    try {
      const refused = await onEncrypt?.(password);
      if (refused) setMarked({ field: 'password', message: refused });
      else onClose?.();
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(o) => !o && !busy && onClose?.()}>
      <DialogContent id="encrypt-copy" className="w-[364px] p-4 sm:max-w-[364px]">
        <DialogHeader className="text-left">
          <DialogTitle>Encrypt the copy</DialogTitle>
        </DialogHeader>
        <form className="flex flex-col gap-3" onSubmit={submit}>
          <PasswordBox id="encrypt-copy-password" label="Password" value={password} message={msg('password')}
            autoFocus help={ENCRYPT_HELP} onChange={setPassword} />
          <PasswordBox id="encrypt-copy-confirm" label="Confirm password" value={again} message={msg('confirm')}
            onChange={setAgain} />
          <DialogFooter>
            <Button type="button" variant="outline" disabled={busy} onClick={() => onClose?.()}>Cancel</Button>
            <Button type="submit" disabled={busy}>{action}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

let activePrompt = null;
let promptResolver = null;
let promptVersion = 0;
let hosts = 0;
const promptListeners = new Set();
const notifyPrompt = () => {
  promptVersion++;
  for (const fn of promptListeners) fn();
};

/** Prompts the user for the password of an encrypted Word file; returns null when cancelled, or undefined without a UI host. */
export function promptOpenPassword(name, error = '') {
  if (!hosts) return Promise.resolve(undefined);
  return new Promise((resolve) => {
    promptResolver?.(null);
    promptResolver = resolve;
    activePrompt = { name, error, key: ++promptVersion };
    notifyPrompt();
  });
}

function finishPrompt(value) {
  const resolve = promptResolver;
  promptResolver = null;
  activePrompt = null;
  notifyPrompt();
  resolve?.(value);
}

/** App-level dialog for entering a password when opening an encrypted .docx file. */
export function OpenPasswordDialog() {
  useEffect(() => {
    hosts++;
    return () => {
      hosts--;
      if (hosts === 0 && promptResolver) finishPrompt(null);
    };
  }, []);
  const state = useSyncExternalStore((fn) => (promptListeners.add(fn), () => promptListeners.delete(fn)), () => activePrompt);
  const [password, setPassword] = useState('');
  const [error, setError] = useState('');

  useEffect(() => {
    setPassword('');
    setError(state?.error ?? '');
  }, [state?.key, state?.error]);

  if (!state) return null;
  const submit = (e) => {
    e.preventDefault();
    if (!password) {
      setError(ENTER_A_PASSWORD);
      return;
    }
    finishPrompt(password);
  };

  return (
    <Dialog open onOpenChange={(o) => !o && finishPrompt(null)}>
      <DialogContent id="open-password" className="w-[364px] p-4 sm:max-w-[364px]">
        <DialogHeader className="text-left">
          <DialogTitle>Password required</DialogTitle>
        </DialogHeader>
        <p className="text-xs text-muted-foreground">{`${state.name} is protected with a password.`}</p>
        <form className="flex flex-col gap-3" onSubmit={submit}>
          <PasswordBox id="open-password-input" label="Password" value={password} message={error || null}
            autoFocus onChange={setPassword} />
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => finishPrompt(null)}>Cancel</Button>
            <Button type="submit">Open</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
