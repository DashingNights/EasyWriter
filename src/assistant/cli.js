'use strict';
// The assistant through the user's own Claude Code or Codex (SPEC §7i Coding CLIs): finding the CLI, its version, sign-in and
// models; the arguments of one run; its JSON lines as assistant.event events. Each run gets EasyWriter's MCP server on its command
// line (bin/easywriter-agent.js with the per-start key in EASYWRITER_ASSISTANT, src/agent-server.js), never in the CLI's own
// config files, and no built-in tools but the CLI's own web search while settings.assistant.providerSearch is on (search.js).
// Electron-free, so test/assistant-cli.test.mjs runs it under Node.
const { execFile, spawn } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

const HOME = os.homedir();
const WIN = process.platform === 'win32';
const MAC = process.platform === 'darwin';
const LOCAL = process.env.LOCALAPPDATA || path.join(HOME, 'AppData', 'Local');
const ROAMING = process.env.APPDATA || path.join(HOME, 'AppData', 'Roaming');
const KEY_VAR = 'EASYWRITER_ASSISTANT'; // the bridge's env: the key that makes its calls the in-app assistant's
const SERVER = 'easywriter'; // the MCP server's name in the run: Claude names its tools mcp__easywriter__<tool>
// The CLIs (settings.assistant.provider): the executable, the folders their installers use besides PATH (`dirs(sys)`), the copy
// an app brings (`app(sys)`), the settings fields, how to install and sign in. `sys` = {platform, arch, home, PATH} (here(); the
// tests pass a Mac). Efforts from `claude --help` (2.1.274) and Codex's model_reasoning_effort values (0.154.0).
const CLIS = {
  claude: {
    // label: the app name, then the CLI (the user, 2026-10-26, as ChatGPT (Codex)).
    label: 'Claude (Claude Code)', bin: 'claude', npm: '@anthropic-ai/claude-code', pathField: 'claudePath', modelField: 'claudeModel', effortField: 'claudeEffort',
    // ~/.local/bin: the native installer's link.
    dirs: (s) => [path.join(s.home, '.local', 'bin'), path.join(s.home, '.claude', 'local'), '/opt/homebrew/bin', '/usr/local/bin'],
    // The Claude app keeps its own Claude Code per version, the newest one is used: on Windows <version>/<build>/claude.exe, on
    // a Mac <version>/claude.app/Contents/MacOS/claude (from a GitHub issue, unverified).
    app: (s) => (s.platform === 'darwin'
      ? newestIn(path.join(s.home, 'Library', 'Application Support', 'Claude', 'claude-code'), path.join('claude.app', 'Contents', 'MacOS', 'claude'), false)
      : newestIn(path.join(ROAMING, 'Claude', 'claude-code'), s.platform === 'win32' ? 'claude.exe' : 'claude')),
    // Not found: the Claude app brings Claude Code with it on Windows; a Mac installs it in Terminal.
    ...(MAC ? {
      install: 'Install Claude Code in Terminal with curl -fsSL https://claude.ai/install.sh | bash, then open Settings again.', installUrl: 'https://code.claude.com/docs/en/setup',
      login: 'Run claude in Terminal and sign in.',
    } : {
      install: 'Download the Claude app for Windows, then open Settings again.', installUrl: 'https://claude.com/download',
      login: 'Run claude in a terminal and sign in.',
    }),
    efforts: ['low', 'medium', 'high', 'xhigh', 'max'],
  },
  codex: {
    // label: the name the user knows it by (2026-10-26).
    label: 'ChatGPT (Codex)', bin: 'codex', npm: '@openai/codex', pathField: 'codexPath', modelField: 'codexModel', effortField: 'codexEffort',
    // A Mac: ~/.local/bin, where Codex's install script links it.
    dirs: (s) => [s.platform === 'darwin' ? path.join(s.home, '.local', 'bin') : path.join(LOCAL, 'Programs', 'OpenAI', 'Codex', 'bin'),
      path.join(s.home, '.codex', 'packages', 'standalone', 'current', 'bin'), '/opt/homebrew/bin', '/usr/local/bin'],
    // The Codex and ChatGPT apps' own copy on a Mac (unverified).
    app: (s) => (s.platform !== 'darwin' ? null : ['/Applications', path.join(s.home, 'Applications')]
      .flatMap((d) => ['Codex.app', 'ChatGPT.app'].map((a) => path.join(d, a, 'Contents', 'Resources', 'codex'))).find(isFile) ?? null),
    // Not found: the ChatGPT app for Windows brings Codex with it (the user, 2026-10-26); a Mac installs it in Terminal (its README).
    ...(MAC ? {
      install: 'Install Codex in Terminal with curl -fsSL https://chatgpt.com/codex/install.sh | sh, then open Settings again.', installUrl: 'https://github.com/openai/codex',
      login: 'Run codex login in Terminal.',
    } : {
      install: 'Download the ChatGPT app for Windows, then open Settings again.', installUrl: 'https://chatgpt.com/download/',
      login: 'Run codex login in a terminal.',
    }),
    efforts: ['minimal', 'low', 'medium', 'high', 'xhigh'],
  },
  agy: {
    label: 'Google AI (Antigravity)', bin: 'agy', npm: '', pathField: 'agyPath', modelField: 'agyModel', effortField: 'agyEffort',
    dirs: (s) => [
      path.join(s.home, '.gemini', 'bin'),
      path.join(s.home, '.local', 'bin'),
      ...(s.platform === 'win32' ? [path.join(LOCAL, 'Programs', 'Antigravity', 'bin')] : ['/opt/homebrew/bin', '/usr/local/bin']),
    ],
    app: () => null,
    ...(MAC ? {
      install: 'Install Antigravity CLI, then open Settings again.', installUrl: 'https://antigravity.google/docs/getting-started',
      login: 'Run agy in Terminal and sign in.',
    } : {
      install: 'Install Antigravity CLI, then open Settings again.', installUrl: 'https://antigravity.google/docs/getting-started',
      login: 'Run agy in a terminal and sign in.',
    }),
    efforts: ['low', 'medium', 'high', 'xhigh', 'max'],
  },
};
const CLAUDE_MODELS = [['opus', 'Opus'], ['sonnet', 'Sonnet'], ['haiku', 'Haiku']]; // aliases of the latest of each
const AGY_EFFORTS = ['low', 'medium', 'high', 'xhigh', 'max'];
const AGY_EFFORT_RE = /-(low|medium|high|xhigh|max)$/i;
const AGY_LABEL_EFFORT_RE = /\s+\((low|medium|high|xhigh|max)\)$/i;
const isAgyOrchestrator = (id, label = '') => /orchestrator/i.test(`${id} ${label}`);
const SIGNED_OUT = /not logged in|log ?in|unauthori[sz]ed|\b401\b|authenticat|api key/i;

const isCli = (id) => Object.hasOwn(CLIS, id);
const str = (v) => (typeof v === 'string' ? v.trim() : '');

const isFile = (f) => !!fs.statSync(f, { throwIfNoEntry: false })?.isFile();

/** The native executable behind an npm install's `<bin>.cmd` shim: the `<bin>.exe` its package holds (Codex: vendor/<triple>/
 * codex/codex.exe, maybe in a nested platform package), or null. A .cmd needs a shell, and the prompt and arguments would go
 * through its quoting. */
function fromShim(id, cmd) {
  if (!CLIS[id].npm) return null;
  const pkg = path.join(path.dirname(cmd), 'node_modules', ...CLIS[id].npm.split('/'));
  try {
    const hit = fs.readdirSync(pkg, { recursive: true }).find((f) => path.basename(String(f)).toLowerCase() === `${CLIS[id].bin}.exe`);
    return hit ? path.join(pkg, String(hit)) : null;
  } catch {
    return null;
  }
}

/** The native Codex behind an npm install on a Mac: `<prefix>/bin/codex` links to the package's bin/codex.js (`#!/usr/bin/env
 * node`), and the package holds vendor/<triple>/…/codex (maybe in a nested platform package, @openai/codex-darwin-arm64). Else
 * `file` itself, which still runs with node on the merged PATH. */
function fromLink(file, s) {
  let real;
  try { real = fs.realpathSync(file); } catch { return file; }
  if (!/\.js$/i.test(real)) return file;
  const pkg = path.dirname(path.dirname(real));
  const triple = s.arch === 'arm64' ? 'aarch64-apple-darwin' : 'x86_64-apple-darwin';
  try {
    const hit = fs.readdirSync(pkg, { recursive: true }).map(String).find((f) => {
      const p = f.split(/[\\/]/);
      const i = p.indexOf('vendor');
      return i >= 0 && p[i + 1] === triple && p.at(-1) === 'codex' && isFile(path.join(pkg, f));
    });
    return hit ? path.join(pkg, hit) : file;
  } catch {
    return file;
  }
}

/** The executable of CLI `id` on `s` (here()): settings.assistant's custom path when it is a file, else `cached` (from the
 * hidden per-provider profile) when it is still a file, else the first on s.PATH or in CLIS.dirs, else the copy an app brings,
 * or null. Windows: an .exe, or the one behind an npm .cmd shim (fromShim); a Mac: an npm-linked codex resolves to its native
 * binary (fromLink). */
function find(id, custom, s = here(), cached = '') {
  const win = s.platform === 'win32';
  const native = (f) => (win && /\.cmd$/i.test(f) ? fromShim(id, f) : s.platform === 'darwin' && id === 'codex' ? fromLink(f, s) : f);
  const own = str(custom);
  if (own) return isFile(own) ? native(own) : null;
  const saved = str(cached);
  if (saved && isFile(saved)) return native(saved);
  const names = win ? [`${CLIS[id].bin}.exe`, `${CLIS[id].bin}.cmd`] : [CLIS[id].bin];
  for (const dir of [...(s.PATH || '').split(path.delimiter).filter(Boolean), ...CLIS[id].dirs(s)]) {
    for (const name of names) {
      const file = path.join(dir, name);
      const exe = isFile(file) && native(file);
      if (exe) return exe;
    }
  }
  return CLIS[id].app(s);
}

/** The newest `<dir>/<version>/<build>/<name>` by version number (`build` false: `<dir>/<version>/<name>`), else null. A
 * claude-code-vm folder holds a Linux binary and is skipped. */
function newestIn(dir, name, build = true) {
  const list = (d) => { try { return fs.readdirSync(d); } catch { return []; } };
  const parts = (v) => v.split('.').map((n) => Number(n) || 0);
  const newer = (a, b) => { const x = parts(a), y = parts(b); for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (y[i] ?? 0) - (x[i] ?? 0); return 0; };
  for (const v of list(dir).filter((v) => v !== 'claude-code-vm').sort(newer)) {
    if (!build) { if (isFile(path.join(dir, v, name))) return path.join(dir, v, name); continue; }
    for (const b of list(path.join(dir, v))) if (isFile(path.join(dir, v, b, name))) return path.join(dir, v, b, name);
  }
  return null;
}

// The PATH of the user's login shell (a Mac). An app started from Finder gets /usr/bin:/bin:/usr/sbin:/sbin, without Homebrew,
// ~/.local/bin or node. Only PATH is taken: an ANTHROPIC_API_KEY exported in .zshrc would make `claude -p` bill that key
// instead of the user's subscription.
const MARK = '__EASYWRITER_PATH__'; // around the PATH, since interactive startup files may print banners
let shellPath = ''; // the login PATH once read
let shellRead = null; // Promise of it, once per app run

/** The PATH between the first two MARK lines of the login shell's output, else ''. Pure. */
function pathBetween(out) {
  const p = String(out ?? '').split(MARK);
  return p.length >= 3 ? p[1].trim() : '';
}

/** Reads the login shell's PATH once (`$SHELL -ilc`, 5 s); '' when not a Mac or it fails, so find keeps the app's PATH. */
function loginPath() {
  if (!MAC) return Promise.resolve('');
  shellRead ??= new Promise((resolve) => {
    execFile(process.env.SHELL || '/bin/zsh', ['-ilc', `echo ${MARK}; /usr/bin/printenv PATH; echo ${MARK}`],
      { timeout: 5000, maxBuffer: 1 << 20, env: { ...process.env, DISABLE_AUTO_UPDATE: 'true', ZSH_TMUX_AUTOSTART: 'false' } },
      (e, out) => resolve(shellPath = pathBetween(out)));
  });
  return shellRead;
}

/** This machine for find; PATH = the login shell's PATH (once read), then the app's. */
const here = () => ({ platform: process.platform, arch: process.arch, home: HOME, PATH: [shellPath, process.env.PATH].filter(Boolean).join(path.delimiter) });

/** The app's env, with the merged PATH on a Mac once the login PATH is read, so a `#!/usr/bin/env node` CLI finds node. */
const envWithPath = () => (shellPath ? { ...process.env, PATH: here().PATH } : process.env);

/** Prepares an isolated home directory for Antigravity CLI so it skips ~/.gemini/config (no global MCP servers, no cmd.exe
 * spawns, no user skills) while still authenticating through the OS keyring, and keeps last_check.timestamp fresh so the
 * background updater does not spawn a detached console process. */
function ensureAgyHome(homeDir) {
  const cliDir = path.join(homeDir, '.gemini', 'antigravity-cli');
  fs.mkdirSync(cliDir, { recursive: true });
  const stamp = path.join(cliDir, 'last_check.timestamp');
  const st = fs.statSync(stamp, { throwIfNoEntry: false });
  if (!st || Date.now() - st.mtimeMs > 12 * 3600 * 1000) {
    fs.writeFileSync(stamp, '');
  }
  return homeDir;
}

const agyEnvFor = (homeDir) => ({ USERPROFILE: homeDir, HOME: homeDir });

/** Runs `file args` → {code, out, err}, killed after `ms`. */
const quick = (file, args, ms = 10000, extraEnv = null) => new Promise((resolve) => {
  const env = extraEnv ? { ...envWithPath(), ...extraEnv } : envWithPath();
  execFile(file, args, { timeout: ms, windowsHide: true, maxBuffer: 1 << 20, env }, (e, out, err) => resolve({ code: e ? (e.code ?? 1) : 0, out: String(out), err: String(err) }));
});

/** Codex's models: its models_cache.json (CODEX_HOME, else ~/.codex) lists the ones the signed-in account can pick. */
function codexModels() {
  try {
    const dir = process.env.CODEX_HOME || path.join(HOME, '.codex');
    const { models } = JSON.parse(fs.readFileSync(path.join(dir, 'models_cache.json'), 'utf8'));
    return models.filter((m) => m.visibility !== 'hide' && m.slug).map((m) => [m.slug, m.display_name || m.slug]);
  } catch {
    return [];
  }
}

/** Parses `agy models` tab-separated `<slug>\t<label>` lines into grouped base models and their permitted efforts/slugs:
 * {models: [[id, label]], efforts: string[], modelEfforts: {[id]: string[]}, modelSlugs: {[id]: {[effort]: slug}}}. */
function parseAgyModels(out) {
  const order = [];
  const byId = new Map();
  const allEfforts = new Set();
  for (const raw of String(out ?? '').split('\n')) {
    const line = raw.trim();
    if (!line || !line.includes('\t')) continue;
    const [slug, ...rest] = line.split('\t');
    const id = slug.trim();
    const label = rest.join('\t').trim() || id;
    if (!id || isAgyOrchestrator(id, label)) continue;
    const sm = id.match(AGY_EFFORT_RE);
    const lm = label.match(AGY_LABEL_EFFORT_RE);
    if (sm && lm && sm[1].toLowerCase() === lm[1].toLowerCase()) {
      const effort = sm[1].toLowerCase();
      const baseId = id.slice(0, -sm[0].length);
      const baseLabel = label.slice(0, -lm[0].length);
      if (!byId.has(baseId)) {
        byId.set(baseId, { id: baseId, label: baseLabel, slugs: {} });
        order.push(baseId);
      }
      byId.get(baseId).slugs[effort] = id;
      allEfforts.add(effort);
    } else if (!byId.has(id)) {
      byId.set(id, { id, label, slugs: null });
      order.push(id);
    }
  }
  const sortEfforts = (list) => AGY_EFFORTS.filter((e) => list.includes(e));
  const models = [];
  const modelEfforts = {};
  const modelSlugs = {};
  for (const baseId of order) {
    const entry = byId.get(baseId);
    models.push([entry.id, entry.label]);
    if (entry.slugs) {
      modelEfforts[entry.id] = sortEfforts(Object.keys(entry.slugs));
      modelSlugs[entry.id] = entry.slugs;
    } else {
      modelEfforts[entry.id] = [];
    }
  }
  return { models, efforts: sortEfforts([...allEfforts]), modelEfforts, modelSlugs };
}

/** The sign-in line of `claude auth status --json`, `codex login status`, or `agy models` → {signedIn, account}. */
function signInOf(id, { code, out, err = '' }) {
  if (id === 'agy') {
    const parsed = parseAgyModels(out);
    const signedIn = code === 0 && parsed.models.length > 0 && !SIGNED_OUT.test(`${out}\n${err}`);
    return { signedIn, account: signedIn ? `${parsed.models.length} models` : '' };
  }
  if (id === 'codex') {
    const line = `${out}\n${err}`.split('\n').map((l) => l.trim()).find((l) => /logged in/i.test(l)) ?? ''; // codex prints it on stderr
    return { signedIn: code === 0 && !!line && !/not logged in/i.test(line), account: line.replace(/^logged in using /i, '') };
  }
  try {
    const j = JSON.parse(out);
    return { signedIn: j.loggedIn === true, account: [j.authMethod, j.subscriptionType].filter(Boolean).join(', ') };
  } catch {
    return { signedIn: false, account: '' };
  }
}

const probes = new Map(); // `${id}|${file}` → Promise of the probe, kept a minute (the Settings dialog asks on every edit)

/** CLI `id` with settings.assistant `a` → {id, label, path, version, signedIn, account, state: ready | not_found | signed_out,
 * hint, models: [[id, label]], efforts, modelEfforts?, modelSlugs?}. Uses the cached executable path in `a.profiles[id].resolvedPath`
 * (and for `agy`, its cached model list) unless `fresh` is true or a custom path is set. */
async function probe(id, a = {}, fresh = false, { agyHome } = {}) {
  const c = CLIS[id];
  const custom = str(a[c.pathField]);
  const prof = a?.profiles?.[id];
  const cached = fresh || custom ? '' : str(prof?.resolvedPath);
  if (!custom && !(cached && isFile(cached))) await loginPath();
  const file = find(id, custom, here(), cached);
  const base = { id, label: c.label, path: file, models: id === 'claude' ? CLAUDE_MODELS : id === 'codex' ? codexModels() : [], efforts: c.efforts };
  if (!file) return { ...base, version: '', signedIn: false, account: '', state: 'not_found', hint: c.install, url: c.installUrl ?? null };
  if (id === 'agy' && !fresh && cached && file === cached && Array.isArray(prof?.models) && prof.models.length && prof.version) {
    return {
      ...base,
      version: prof.version,
      signedIn: true,
      account: `${prof.models.length} models`,
      state: 'ready',
      hint: '',
      models: prof.models,
      efforts: prof.efforts?.length ? prof.efforts : c.efforts,
      modelEfforts: prof.modelEfforts ?? {},
      modelSlugs: prof.modelSlugs ?? {},
    };
  }
  const k = `${id}|${file}`;
  if (fresh || !probes.has(k) || probes.get(k).at < Date.now() - 60000) {
    const extraEnv = id === 'agy' ? agyEnvFor(ensureAgyHome(agyHome || path.join(os.tmpdir(), 'easywriter-agy-home'))) : null;
    const statusCall = id === 'claude' ? quick(file, ['auth', 'status', '--json'])
      : id === 'agy' ? quick(file, ['models'], 15000, extraEnv) : quick(file, ['login', 'status']);
    const p = Promise.all([quick(file, ['--version'], 10000, extraEnv), statusCall]);
    probes.set(k, { at: Date.now(), p });
  }
  const [v, s] = await probes.get(k).p;
  const version = v.code === 0 ? v.out.trim().split('\n')[0] : '';
  if (!version) return { ...base, version: '', signedIn: false, account: '', state: 'not_found', hint: `${file} did not run. ${c.install}`, url: c.installUrl ?? null };
  const sign = signInOf(id, s);
  const extra = id === 'agy' ? (() => {
    const parsed = parseAgyModels(s.out);
    return { models: parsed.models, efforts: parsed.efforts.length ? parsed.efforts : c.efforts, modelEfforts: parsed.modelEfforts, modelSlugs: parsed.modelSlugs };
  })() : {};
  return { ...base, ...extra, version, ...sign, state: sign.signedIn ? 'ready' : 'signed_out', hint: sign.signedIn ? '' : c.login };
}

/** A TOML value for Codex's -c (JSON strings and arrays of strings are valid TOML). */
const toml = (v) => JSON.stringify(v);

// Claude Code's own web tools, on while `search` (settings.assistant.providerSearch): its calls stream as tool_use blocks by these names.
const CLAUDE_WEB = ['WebSearch', 'WebFetch'];

/** The arguments of one Claude Code run (`claude --help`, 2.1.274): print mode, the prompt on stdin, stream-json with partial
 * messages, only EasyWriter's MCP server (`link` = {command, args}) and none of the user's settings, hooks, CLAUDE.md, skills
 * or MCP servers, no built-in tools (with `search`: only CLAUDE_WEB), EasyWriter's tools allowed without asking (the app's
 * permission mode decides), anything else refused. `systemFile`: the system prompt's file; `resume`: the session id of the turn
 * before. --tools and --allowedTools take a comma-separated list (`claude --help`, 2.1.309). */
function claudeArgs({ link, model, effort, systemFile, resume, search = false }) {
  const mcp = { mcpServers: { [SERVER]: { command: link.command, args: link.args, env: { ELECTRON_RUN_AS_NODE: '1', [KEY_VAR]: `\${${KEY_VAR}}` } } } };
  const web = search ? CLAUDE_WEB : [];
  return [
    '-p', '--output-format', 'stream-json', '--verbose', '--include-partial-messages',
    '--mcp-config', JSON.stringify(mcp), '--strict-mcp-config', '--setting-sources', '', '--disable-slash-commands',
    '--tools', web.join(','), '--allowedTools', [`mcp__${SERVER}`, ...web].join(','), '--permission-mode', 'dontAsk',
    ...(model ? ['--model', model] : []), ...(effort ? ['--effort', effort] : []),
    ...(systemFile ? ['--system-prompt-file', systemFile] : []), ...(resume ? ['--resume', resume] : []),
  ];
}

// Codex's own tools, turned off for EasyWriter's runs (`codex features list`, 0.154.0); its web search is off unless `search`.
const CODEX_OFF = ['shell_tool', 'unified_exec', 'view_image', 'apps', 'plugins', 'memories', 'browser_use', 'computer_use', 'image_generation', 'multi_agent'];

/** The arguments of one Codex run (`codex exec --help`, 0.154.0): JSON lines, the prompt on stdin ('-'), outside a git repository,
 * without ~/.codex/config.toml (its sign-in still counts), none of its own tools (CODEX_OFF) and a read-only sandbox in case one is
 * left, never asking, its web search live with `search` (settings.assistant.providerSearch) and else off, EasyWriter's MCP server
 * by -c with its tools approved (the app's permission mode decides) and the key passed through by name. `resume`: the thread id of
 * the turn before (exec resume has no --sandbox, so the sandbox goes by -c too). */
function codexArgs({ link, model, effort, system, resume, search = false }) {
  const s = `mcp_servers.${SERVER}`;
  const opts = [
    '--json', '--skip-git-repo-check', '--ignore-user-config',
    '-c', 'sandbox_mode="read-only"', '-c', 'approval_policy="never"',
    ...CODEX_OFF.flatMap((f) => ['-c', `features.${f}=false`]), '-c', `web_search=${toml(search ? 'live' : 'disabled')}`,
    '-c', `${s}.command=${toml(link.command)}`, '-c', `${s}.args=${toml(link.args)}`, '-c', `${s}.env={ELECTRON_RUN_AS_NODE="1"}`,
    '-c', `${s}.env_vars=${toml([KEY_VAR])}`, '-c', `${s}.default_tools_approval_mode="approve"`, '-c', `${s}.tool_timeout_sec=600`,
    ...(model ? ['-m', model] : []), ...(effort ? ['-c', `model_reasoning_effort=${toml(effort)}`] : []),
    ...(system ? ['-c', `developer_instructions=${toml(system)}`] : []),
  ];
  return resume ? ['exec', 'resume', ...opts, resume, '-'] : ['exec', ...opts, '-'];
}

/** Resolves an Antigravity (model, effort) pair into {modelArg, effortArg} without triggering agy's slug-vs-effort conflict. */
function resolveAgyModel(model, effort, modelSlugs = {}, modelEfforts = {}) {
  const m = str(model);
  const e = str(effort).toLowerCase();
  if (!m || isAgyOrchestrator(m)) return { modelArg: '', effortArg: e };
  const slugs = modelSlugs?.[m];
  if (slugs) {
    if (e && slugs[e]) return { modelArg: slugs[e], effortArg: '' };
    const avail = AGY_EFFORTS.filter((k) => slugs[k]);
    if (e && avail.length) {
      const idx = AGY_EFFORTS.indexOf(e);
      const pick = [...avail].reverse().find((k) => AGY_EFFORTS.indexOf(k) <= idx) || avail[0];
      return { modelArg: slugs[pick], effortArg: '' };
    }
    const def = slugs.medium || slugs.high || slugs[avail[0]] || '';
    return { modelArg: def, effortArg: '' };
  }
  const noEffort = Array.isArray(modelEfforts?.[m]) && modelEfforts[m].length === 0;
  return { modelArg: m, effortArg: noEffort || AGY_EFFORT_RE.test(m) ? '' : e };
}

/** Workspace `.agents/mcp_config.json` content for an Antigravity CLI run: only EasyWriter's bridge with the per-start key. */
function agyMcpConfig(link, key) {
  return {
    mcpServers: {
      [SERVER]: {
        command: link.command,
        args: link.args,
        env: { ELECTRON_RUN_AS_NODE: '1', [KEY_VAR]: key },
      },
    },
  };
}

/** Workspace `.agents/agents/easywriter.md` content for an Antigravity CLI clean-room run: strips built-in coding, shell, file
 * write, browser, and subagent tools down to MCP + schema reading (plus `search_web` only when `search` is enabled), turns off
 * command execution, and carries EasyWriter's own system prompt and human writing guide as the agent body. */
function agyAgentDoc({ system = '', search = false } = {}) {
  const tools = ['read_file', ...(search ? ['search_web'] : [])];
  const preamble = [
    'Clean-room EasyWriter session: use only the `easywriter` MCP server tools' + (search ? ' and web search' : '') + '.',
    'Ignore all external skills, plugins, workspace rules, and any MCP servers other than `easywriter`.',
    'Never invoke shell commands, file writes, or browser tools.',
  ].join(' ');
  return [
    '---',
    'name: easywriter',
    'description: EasyWriter clean-room assistant',
    'mainAgent: true',
    'tools:',
    ...tools.map((t) => `  - ${t}`),
    'commandExecutionPolicy: off',
    '---',
    preamble,
    ...(system ? ['', system] : []),
    '',
  ].join('\n');
}

/** The arguments of one Antigravity CLI run (`agy --help`, 1.5.21): NDJSON stream-json in and out, custom clean-room agent
 * (`easywriter`), slash commands off, toolPermission request-review (soft-denying any unapproved MCP server in headless mode),
 * permissions scoped to EasyWriter's MCP server (plus read_url when `search` is on) and denying shell/file writes/browser. */
function agyArgs({ model, effort, resume, search = false, modelSlugs, modelEfforts }) {
  const deny = ['command(*)', 'write_file(*)', 'execute_url(*)', 'download_url(*)'];
  if (!search) deny.push('read_url(*)');
  const settings = {
    toolPermission: 'request-review',
    allowNonWorkspaceAccess: false,
    permissions: {
      allow: [`mcp(${SERVER}/*)`, ...(search ? ['read_url(*)'] : [])],
      deny,
    },
  };
  const { modelArg, effortArg } = resolveAgyModel(model, effort, modelSlugs, modelEfforts);
  return [
    '--input-format', 'stream-json', '--output-format', 'stream-json',
    '--agent', SERVER, '--disable-slash-commands',
    '--settings', JSON.stringify(settings),
    ...(modelArg ? ['--model', modelArg] : []),
    ...(effortArg ? ['--effort', effortArg] : []),
    ...(resume ? ['--conversation', resume] : []),
  ];
}

const toolOf = (name) => String(name ?? '').replace(`mcp__${SERVER}__`, '');
const textOf = (content) => (typeof content === 'string' ? content
  : Array.isArray(content) ? content.map((p) => (p?.type === 'text' ? p.text : p?.type === 'image' ? '[image]' : '')).join('') : '');
const signedOut = (id, message) => (SIGNED_OUT.test(message)
  ? { type: 'error', code: 'signed_out', message: `${CLIS[id].label} is not signed in. ${CLIS[id].login}` } : { type: 'error', message });

/** One stream-json line of Claude Code → events. `st` keeps the session id, the MCP server's state at init and the tool names by id. */
function parseClaude(st, msg) {
  st.names ??= {};
  if (msg.session_id) st.session = msg.session_id;
  if (msg.type === 'system' && msg.subtype === 'init') {
    st.mcp = msg.mcp_servers?.find((s) => s.name === SERVER)?.status ?? 'missing';
    return [];
  }
  if (msg.type === 'stream_event') {
    const d = msg.event?.type === 'content_block_delta' ? msg.event.delta : null;
    if (d?.type === 'text_delta' && d.text) return [{ type: 'delta', text: d.text }];
    if (d?.type === 'thinking_delta' && d.thinking) return [{ type: 'reasoning', text: d.thinking }];
    return [];
  }
  const blocks = Array.isArray(msg.message?.content) ? msg.message.content : [];
  if (msg.type === 'assistant') {
    return blocks.filter((b) => b.type === 'tool_use').map((b) => {
      st.names[b.id] = toolOf(b.name);
      return { type: 'tool_start', id: b.id, name: toolOf(b.name), args: b.input ?? {} };
    });
  }
  if (msg.type === 'user') {
    return blocks.filter((b) => b.type === 'tool_result')
      .map((b) => ({ type: 'tool_end', id: b.tool_use_id, name: st.names[b.tool_use_id] ?? '', ok: !b.is_error, result: textOf(b.content) }));
  }
  if (msg.type === 'result') {
    if (msg.is_error || msg.subtype !== 'success') return [signedOut('claude', String(msg.result || msg.errors?.join(' ') || msg.subtype || `${CLIS.claude.label} failed`))];
    const u = msg.usage ?? {};
    const prompt = (u.input_tokens || 0) + (u.cache_read_input_tokens || 0) + (u.cache_creation_input_tokens || 0);
    return [{ type: 'done', session: st.session ?? null, usage: { prompt, completion: u.output_tokens || 0 }, ...(Number.isFinite(msg.total_cost_usd) && { cost: msg.total_cost_usd }) }];
  }
  return [];
}

/** One `codex exec --json` line → events. `st` keeps the thread id and the text sent per item (item.updated may repeat it).
 * Items of type error are notices (skills trimmed, transport fallbacks) and top-level errors are retries: only turn.failed ends.
 * A web_search item (its own search, {id, query, action: {type: search | open_page | find_in_page, ...}, results?}; exec_events.rs)
 * is a tool named WebSearch, as Claude Code's: both its events come when it completes, since it may start without its query. */
function parseCodex(st, msg) {
  st.sent ??= {};
  const it = msg.item;
  switch (msg.type) {
    case 'thread.started':
      st.session = msg.thread_id;
      return [];
    case 'item.started':
    case 'item.updated':
    case 'item.completed': {
      if (!it) return [];
      if (it.type === 'agent_message' || it.type === 'reasoning') {
        const text = String(it.text ?? '');
        const from = st.sent[it.id] ?? 0;
        st.sent[it.id] = text.length;
        return text.length > from ? [{ type: it.type === 'agent_message' ? 'delta' : 'reasoning', text: text.slice(from) }] : [];
      }
      if (it.type === 'web_search') {
        if (msg.type !== 'item.completed') return [];
        const args = { query: String(it.query ?? ''), ...(it.action && { action: it.action }) };
        const result = Array.isArray(it.results) ? `${it.results.length} results` : args.query;
        return [{ type: 'tool_start', id: it.id, name: 'WebSearch', args }, { type: 'tool_end', id: it.id, name: 'WebSearch', ok: true, result }];
      }
      const tool = it.type === 'mcp_tool_call' ? { name: it.tool, args: it.arguments ?? {} }
        : it.type === 'command_execution' ? { name: 'command', args: { command: it.command } } : null;
      if (!tool) return [];
      if (msg.type === 'item.started') return [{ type: 'tool_start', id: it.id, ...tool }];
      if (msg.type !== 'item.completed') return [];
      const ok = it.type === 'mcp_tool_call' ? it.status === 'completed' && !it.error && !it.result?.is_error && !it.result?.isError : it.exit_code === 0;
      const result = it.error?.message ?? textOf(it.result?.content) ?? '';
      return [{ type: 'tool_end', id: it.id, name: tool.name, ok, result: it.type === 'command_execution' ? String(it.aggregated_output ?? '') : result }];
    }
    case 'turn.completed': {
      const u = msg.usage ?? {};
      return [{ type: 'done', session: st.session ?? null, usage: { prompt: (u.input_tokens || 0), completion: u.output_tokens || 0 } }];
    }
    case 'turn.failed':
      return [signedOut('codex', String(msg.error?.message ?? `${CLIS.codex.label} failed`))];
    default:
      return [];
  }
}

/** One `agy --output-format stream-json` line → events. `st` keeps the conversation id and started tool step indices. */
function parseAgy(st, msg) {
  st.started ??= {};
  if (msg.conversation_id) st.session = msg.conversation_id;
  if (msg.event === 'init') return [];
  if (msg.event === 'step_update') {
    const u = msg.step_update;
    if (!u) return [];
    if (u.conversation_id) st.session = u.conversation_id;
    if (u.step_type === 'agent_response') {
      return u.text_delta ? [{ type: 'delta', text: u.text_delta }] : [];
    }
    if (u.step_type === 'tool') {
      const info = u.tool_info ?? {};
      const id = String(u.step_index ?? '');
      let name = '';
      let args = {};
      if (u.tool_name === 'call_mcp_tool') {
        const params = info.parameters ?? {};
        name = String(params.ToolName ?? '').trim();
        args = params.Arguments ?? {};
      } else if (u.tool_name === 'search_web') {
        name = 'WebSearch';
        args = info.parameters ?? {};
      } else if (u.tool_name === 'read_url_content') {
        name = 'WebFetch';
        args = info.parameters ?? {};
      }
      if (!name) return [];
      if (u.state === 'ACTIVE') {
        if (st.started[id]) return [];
        st.started[id] = true;
        return [{ type: 'tool_start', id, name, args }];
      }
      if (u.state === 'DONE') {
        const out = [];
        if (!st.started[id]) {
          st.started[id] = true;
          out.push({ type: 'tool_start', id, name, args });
        }
        const ok = !info.error;
        const result = info.error?.message ?? String(info.output ?? '');
        out.push({ type: 'tool_end', id, name, ok, result });
        return out;
      }
    }
    return [];
  }
  if (msg.event === 'result') {
    const r = msg.result ?? {};
    if (r.conversation_id) st.session = r.conversation_id;
    if (r.status !== 'SUCCESS') return [signedOut('agy', String(r.error || r.status || `${CLIS.agy.label} failed`))];
    const u = r.usage ?? {};
    const prompt = (u.input_tokens || 0) + (u.cache_read_tokens || 0);
    return [{ type: 'done', session: st.session ?? null, usage: { prompt, completion: u.output_tokens || 0 } }];
  }
  return [];
}

/** Ends process `child` and everything it started (Windows: taskkill /T /F; elsewhere its process group). */
function killTree(child) {
  if (!child?.pid || child.exitCode !== null) return;
  if (WIN) execFile('taskkill', ['/pid', String(child.pid), '/T', '/F'], { windowsHide: true }, () => {});
  else try { process.kill(-child.pid, 'SIGKILL'); } catch { child.kill('SIGKILL'); }
}

/** Starts one run of CLI `id` at `file` in folder `cwd` with `args`, the prompt on stdin and the bridge key in its env; each event
 * → `emit`; one `done` or `error` ends it (an exit without either → error with stderr's end). → {kill}. */
function run({ id, file, args, cwd, prompt, key, emit }) {
  const agyEnv = id === 'agy' ? agyEnvFor(ensureAgyHome(path.join(cwd, 'agy-home'))) : null;
  const child = spawn(file, args, { cwd, env: { ...envWithPath(), ...(agyEnv || {}), [KEY_VAR]: key }, windowsHide: true, detached: !WIN, stdio: ['pipe', 'pipe', 'pipe'] });
  const st = {};
  let ended = false;
  let err = '';
  let buf = '';
  const out = (e) => {
    if (ended) return;
    if (e.type === 'done' || e.type === 'error') ended = true;
    emit(e);
  };
  child.stdout.setEncoding('utf8');
  child.stdout.on('data', (chunk) => {
    buf += chunk;
    let i;
    while ((i = buf.indexOf('\n')) >= 0) {
      const line = buf.slice(0, i).trim();
      buf = buf.slice(i + 1);
      if (!line.startsWith('{')) continue;
      try {
        const parse = id === 'claude' ? parseClaude : id === 'agy' ? parseAgy : parseCodex;
        for (const e of parse(st, JSON.parse(line))) out(e);
      } catch { /* not a JSON event */ }
    }
  });
  child.stderr.setEncoding('utf8');
  child.stderr.on('data', (c) => { err = (err + c).slice(-4000); });
  child.on('error', (e) => out({ type: 'error', message: e.message }));
  child.on('close', (code) => {
    const last = err.split('\n').map((l) => l.trim()).filter((l) => l && !/^WARNING/.test(l)).slice(-3).join(' ');
    out(signedOut(id, last || `${CLIS[id].label} stopped (exit code ${code}).`));
  });
  child.stdin.on('error', () => {});
  child.stdin.end(id === 'agy' ? `${JSON.stringify({ event: 'user', message: { content: prompt } })}\n` : prompt);
  return { st, kill: () => { ended = true; killTree(child); } };
}

module.exports = {
  CLIS, KEY_VAR, isCli, isAgyOrchestrator, find, newestIn, pathBetween, probe, signInOf, codexModels,
  parseAgyModels, resolveAgyModel, agyMcpConfig, agyAgentDoc, claudeArgs, codexArgs, agyArgs,
  parseClaude, parseCodex, parseAgy, run, killTree,
};
