'use strict';
// Hidden per-provider assistant configuration (CLI and API providers): shared pure helpers for main, renderer, and tests.
// Every provider keeps its own saved configuration under settings.assistant.profiles[provider] so switching between providers
// restores each provider's settings (model, effort, thinking, custom path, cached executable resolvedPath, qwenModels) without
// losing prior configuration. API keys remain in their encrypted top-level fields (src/provider-keys.js).

const DEFAULT_QWEN_MODELS = ['qwen3.7-plus', 'qwen3.7-flash', 'qwen3.8-flash', 'qwen3.8-max'];
const THINKING_LEVELS = ['auto', 'low', 'medium', 'high', 'xhigh', 'max'];
const isOrchestrator = (m) => /orchestrator/i.test(String(m ?? ''));
const str = (v) => (typeof v === 'string' ? v.trim() : '');

const PROFILE_SCHEMA = {
  claude: { kind: 'cli', pathField: 'claudePath', modelField: 'claudeModel', effortField: 'claudeEffort', defaults: { path: '', resolvedPath: '', model: '', effort: '' } },
  codex: { kind: 'cli', pathField: 'codexPath', modelField: 'codexModel', effortField: 'codexEffort', defaults: { path: '', resolvedPath: '', model: '', effort: '' } },
  agy: { kind: 'cli', pathField: 'agyPath', modelField: 'agyModel', effortField: 'agyEffort', defaults: { path: '', resolvedPath: '', model: '', effort: '' } },
  google: { kind: 'api', keyField: 'googleKey', modelField: 'googleModel', defaults: { model: 'gemini-3.8-flash', thinking: 'auto' } },
  deepseek: { kind: 'api', keyField: 'deepseekKey', modelField: 'deepseekModel', defaults: { model: 'deepseek-flash', thinking: 'auto' } },
  qwen: { kind: 'api', keyField: 'qwenKey', modelField: 'qwenModel', modelsField: 'qwenModels', defaults: { model: 'qwen3.7-plus', models: DEFAULT_QWEN_MODELS, thinking: 'auto' } },
};

const ALL_PROVIDERS = Object.keys(PROFILE_SCHEMA);
const API_PROVIDERS = ALL_PROVIDERS.filter((p) => PROFILE_SCHEMA[p].kind === 'api');
const CLI_PROVIDERS = ALL_PROVIDERS.filter((p) => PROFILE_SCHEMA[p].kind === 'cli');

function cleanThinking(v) {
  return THINKING_LEVELS.includes(v) ? v : 'auto';
}

function cleanQwenModels(list) {
  const out = [...new Set((Array.isArray(list) ? list : []).map((m) => str(m)).filter(Boolean))];
  return out.length ? out : [...DEFAULT_QWEN_MODELS];
}

function unwrapRawProfile(raw) {
  if (!raw || typeof raw !== 'object') return null;
  // Migrate from earlier { active, list } shape if present.
  if (Array.isArray(raw.list) && raw.list.length) {
    return raw.list.find((x) => x?.id === raw.active) ?? raw.list[0];
  }
  return raw;
}

function normalizeProviderProfile(provider, raw = {}) {
  const s = PROFILE_SCHEMA[provider];
  if (s.kind === 'cli') {
    const rawModel = str(raw?.model);
    const model = provider === 'agy' && isOrchestrator(rawModel) ? '' : rawModel;
    const effort = model !== rawModel ? '' : str(raw?.effort);
    const base = { path: str(raw?.path), resolvedPath: str(raw?.resolvedPath), model, effort };
    if (provider === 'agy' && Array.isArray(raw?.models) && raw.models.length) {
      return {
        ...base,
        version: str(raw.version),
        models: raw.models.filter((m) => Array.isArray(m) && m.length >= 2 && !isOrchestrator(m[0]) && !isOrchestrator(m[1])),
        efforts: Array.isArray(raw.efforts) ? raw.efforts : [],
        modelEfforts: raw.modelEfforts && typeof raw.modelEfforts === 'object' ? raw.modelEfforts : {},
        modelSlugs: raw.modelSlugs && typeof raw.modelSlugs === 'object' ? raw.modelSlugs : {},
      };
    }
    return base;
  }
  const thinking = cleanThinking(raw?.thinking);
  if (provider === 'qwen') {
    const models = cleanQwenModels(raw?.models);
    const wanted = str(raw?.model) || s.defaults.model;
    return { model: models.includes(wanted) ? wanted : models[0], models, thinking };
  }
  return { model: str(raw?.model) || s.defaults.model, thinking };
}

function extractFromFlat(a = {}, provider) {
  const s = PROFILE_SCHEMA[provider];
  if (s.kind === 'cli') {
    return normalizeProviderProfile(provider, { path: a[s.pathField], model: a[s.modelField], effort: a[s.effortField] });
  }
  return normalizeProviderProfile(provider, {
    model: a[s.modelField],
    ...(s.modelsField ? { models: a[s.modelsField] } : {}),
    thinking: a.thinking,
  });
}

function applyProfileToFlat(target, provider, profile, isCurrentProvider) {
  const s = PROFILE_SCHEMA[provider];
  if (s.kind === 'cli') {
    target[s.pathField] = profile.path;
    target[s.modelField] = profile.model;
    target[s.effortField] = profile.effort;
    return;
  }
  target[s.modelField] = profile.model;
  if (s.modelsField) target[s.modelsField] = [...profile.models];
  if (isCurrentProvider) target.thinking = profile.thinking;
}

/** Normalizes `a` so every provider has a hidden cached config under `profiles[p]` and flat fields mirror it. */
function normalizeAssistant(a = {}) {
  const out = { ...a };
  const rawProfiles = a?.profiles && typeof a.profiles === 'object' ? a.profiles : {};
  const profiles = {};
  for (const p of ALL_PROVIDERS) {
    const raw = unwrapRawProfile(rawProfiles[p]);
    const prof = raw ? normalizeProviderProfile(p, raw) : extractFromFlat(a, p);
    profiles[p] = prof;
    applyProfileToFlat(out, p, prof, out.provider === p);
  }
  out.profiles = profiles;
  return out;
}

function switchProvider(a, nextProvider) {
  return normalizeAssistant({ ...normalizeAssistant(a), provider: nextProvider });
}

function setResolvedPath(a, provider, resolvedPath, extra = null) {
  if (!CLI_PROVIDERS.includes(provider)) return normalizeAssistant(a);
  const norm = normalizeAssistant(a);
  const current = norm.profiles[provider];
  const nextPath = str(resolvedPath);
  const nextProf = extra ? normalizeProviderProfile(provider, { ...current, ...extra, resolvedPath: nextPath })
    : { ...current, resolvedPath: nextPath };
  if (JSON.stringify(current) === JSON.stringify(nextProf)) return norm;
  return normalizeAssistant({
    ...norm,
    profiles: { ...norm.profiles, [provider]: nextProf },
  });
}

/** Merges `patch` onto `a`, keeping each provider's hidden profile and flat fields synchronized. */
function patchAssistant(a = {}, patch = {}) {
  if ('profiles' in patch) return normalizeAssistant({ ...a, ...patch });
  let next = normalizeAssistant(a);
  const targetProvider = 'provider' in patch ? patch.provider : next.provider;
  if ('provider' in patch) next = { ...next, provider: targetProvider };
  const profiles = { ...next.profiles };
  for (const p of ALL_PROVIDERS) {
    const s = PROFILE_SCHEMA[p];
    const profPatch = {};
    if (s.pathField && s.pathField in patch) {
      profPatch.path = patch[s.pathField];
      if (str(patch[s.pathField]) !== profiles[p].path) {
        profPatch.resolvedPath = '';
        if (p === 'agy') profPatch.models = [];
      }
    }
    if (s.modelField && s.modelField in patch) profPatch.model = patch[s.modelField];
    if (s.effortField && s.effortField in patch) profPatch.effort = patch[s.effortField];
    if (s.modelsField && s.modelsField in patch) profPatch.models = patch[s.modelsField];
    if (s.kind === 'api' && 'thinking' in patch && targetProvider === p) profPatch.thinking = patch.thinking;
    if (Object.keys(profPatch).length) {
      profiles[p] = normalizeProviderProfile(p, { ...profiles[p], ...profPatch });
    }
  }
  const rest = { ...patch };
  for (const p of ALL_PROVIDERS) {
    const s = PROFILE_SCHEMA[p];
    delete rest[s.pathField];
    delete rest[s.modelField];
    delete rest[s.effortField];
    delete rest[s.modelsField];
  }
  if (API_PROVIDERS.includes(targetProvider)) delete rest.thinking;
  return normalizeAssistant({ ...next, ...rest, profiles });
}

module.exports = {
  PROFILE_SCHEMA, ALL_PROVIDERS, API_PROVIDERS, CLI_PROVIDERS, DEFAULT_QWEN_MODELS,
  normalizeAssistant, switchProvider, setResolvedPath, patchAssistant,
};
