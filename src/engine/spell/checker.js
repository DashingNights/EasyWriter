// The spellcheck interface the canvas editor asks (docs/plans/engine/plan.md section 1): words in, which are misspelled out, cached
// per word and language so a page that lays out again asks nothing new. A backend answers: on the desktop Electron's webFrame
// checker through preload's api.word.spell, or the harness stub; where that cannot answer, the engine's own dictionary. Plain web code.
import { engineHost } from '../client.js';

/** No dictionary has this word: a checker that passes it is not answering. */
const NO_WORD = 'qzxvkj';
const PART = 5; // words in one call to the engine: the suggestions for a misspelled one take it about 20 ms, and painting waits

/** The engine's dictionary, asked in parts, one after another, and once per word → (word, lang) → its suggestions, or null for a
 * word it knows. `ask(words, lang)` → [[word, [suggestion]]] of the misspelled ones. */
export function engineWords(ask) {
  const answers = new Map(); // `${lang}\n${word}` → a promise of the answer
  let queue = [];
  let busy = false;
  const work = async () => {
    while (queue.length) {
      const { lang } = queue[0];
      const part = queue.filter((q) => q.lang === lang).slice(0, PART);
      queue = queue.filter((q) => !part.includes(q));
      const bad = new Map(await ask(part.map((q) => q.word), lang).catch(() => []));
      for (const q of part) q.done(bad.get(q.word) ?? null);
    }
    busy = false;
  };
  return (word, lang = null) => {
    const key = `${lang ?? ''}\n${word}`;
    if (!answers.has(key)) {
      answers.set(key, new Promise((done) => queue.push({ word, lang, done })));
      if (!busy) {
        busy = true;
        queueMicrotask(work);
      }
    }
    return answers.get(key);
  };
}

/** The engine worker's answer (worker.js proof), asked again once its word list has arrived. */
async function proof(words, lang) {
  const host = engineHost();
  const first = await host.call('proof', [words, lang]);
  if (first) return first;
  await host.dataReady();
  return (await host.call('proof', [words, lang])) ?? [];
}

let own = null; // the user dictionary, which the engine does not know: a promise of its words in lower case

/** The desktop backend: the harness stub when a case set one, else preload's api.word.spell; every call is safe without either.
 * On Windows, Chromium leaves a language Windows has a checker for (English, on most computers) to Windows, and then its calls for
 * one word pass every word and suggest nothing. The engine's dictionary answers there. */
export function desktopBackend(ask = proof) {
  const stub = () => globalThis.__wordTest?.spell ?? null;
  const api = () => stub() ?? globalThis.window?.api?.word?.spell ?? null;
  const engine = engineWords(ask);
  const answers = async () => !!stub() || !!(await api()?.misspelled?.(NO_WORD));
  return {
    async misspelled(word, lang) {
      if (await api()?.misspelled?.(word)) return true;
      if (await answers()) return false;
      own ??= Promise.resolve(api()?.words?.()).then((l) => new Set((l ?? []).map((w) => w.toLowerCase())), () => new Set());
      return !(await own).has(word.toLowerCase()) && !!(await engine(word, lang));
    },
    async suggest(word, lang) {
      const r = await api()?.suggest?.(word);
      if (Array.isArray(r) && r.length) return r;
      return (await answers()) ? [] : (await engine(word, lang)) ?? [];
    },
    async add(word) {
      (await own)?.add(word.toLowerCase());
      return api()?.add?.(word);
    },
    languages: async () => (await api()?.languages?.()) ?? null,
  };
}

/** A checker over `backend` ({misspelled(word, lang), suggest(word, lang), add(word), languages()}) → {check, suggest, add, clear}. */
export function createSpellChecker(backend = desktopBackend()) {
  const cache = new Map(); // `${lang}\n${word}` → misspelled
  const added = new Set(); // words added this session, lower case: the checker's own cache can lag behind an add

  const key = (word, lang) => `${lang ?? ''}\n${word}`;
  /** Whether `word` in `lang` is misspelled; false when the backend fails, so a broken checker draws no squiggles. */
  async function one(word, lang) {
    if (added.has(word.toLowerCase())) return false;
    const k = key(word, lang);
    if (!cache.has(k)) {
      let bad = false;
      try {
        bad = !!(await backend.misspelled(word, lang));
      } catch { /* left unflagged */ }
      cache.set(k, bad);
    }
    return cache.get(k);
  }

  return {
    /** Words `list` ([{word, lang}]) → [misspelled] in the same order. */
    check: (list) => Promise.all(list.map(({ word, lang }) => one(word, lang))),
    /** Up to eight suggestions for `word` in `lang`. */
    async suggest(word, lang) {
      try {
        return (await backend.suggest(word, lang)).slice(0, 8);
      } catch {
        return [];
      }
    },
    /** Adds `word` to the user dictionary. */
    async add(word) {
      added.add(word.toLowerCase());
      for (const k of cache.keys()) if (k.endsWith(`\n${word}`)) cache.delete(k);
      await backend.add(word);
    },
    /** The dictionary languages → {current, available} or null. */
    languages: async () => {
      try {
        return await backend.languages?.();
      } catch {
        return null;
      }
    },
    /** Forgets every answer (the dictionary languages changed). */
    clear: () => cache.clear(),
  };
}
