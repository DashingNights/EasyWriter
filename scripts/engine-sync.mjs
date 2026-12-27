// Brings the Document engine's crates over from Super, whose engine EasyWriter's follows (engine/ORIGIN.md, "Super").
//   node scripts/engine-sync.mjs <Super's repository> <commit>
// It is a three-way merge: EasyWriter's crates at HEAD and Super's at <commit>, from Super's at the commit ORIGIN.md names. All
// three get EasyWriter's names and rustfmt first, so what is left between ORIGIN.md's commit and HEAD is EasyWriter's own edits,
// and those stay. The stored form's sample models come over as they are, since the crates' tests read them. The result is staged,
// conflicts with git's markers in it. Super's repository is only read.
// By hand after it: conflicts, engine/Cargo.toml's dependencies, what calls the engine (crates/wasm, src/engine), and for a new
// stored form form.mjs's VERSION, model.md's rows and EW_SCHEMA_WRITE=1 (test/engine-schema.test.mjs).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { codeOf } from './engine-rename.mjs';

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');
const ORIGIN = path.join(ROOT, 'engine/ORIGIN.md');
/** ORIGIN.md's line that names the commit the crates are at. */
const SYNCED = /^Synced to Super commit `([0-9a-f]{7,40})`/m;

/** The crates that follow Super. `board` and `wasm` are EasyWriter's own. */
export const CRATES = ['chart', 'doc', 'doc-edit', 'doc-layout', 'docbin', 'docx', 'fonts', 'formats', 'geom', 'metafile', 'pdf', 'proof',
  'scene', 'shape'];
const PATHS = CRATES.map((c) => `engine/crates/${c}`);
/** The sample models of every version. The <version>.fields.txt lists beside them are EasyWriter's own, and so are the chart
 * samples: an old chart keeps the look Super drops (doc/src/chart/stored.rs). */
const SAMPLES = 'test/fixtures/engine-models';
// The two test-support crates stay in Super: the tests that use them are behind the crates' `super-fixtures` feature.
const NAME = new RegExp(`\\bsuper([-_])(${[...CRATES, 'smoke-data', 'parity'].sort((a, b) => b.length - a.length).join('|').replaceAll('-', '[-_]')})\\b`, 'g');

/** Super's text of a .rs or .toml file → EasyWriter's: its crates' names, and in Rust the app's name in strings, which users read.
 * `Super` as an identifier (`ChartOf::Super(chart)`) and in comments stays. */
export function fromSuper(text, ext) {
  const named = text.replace(NAME, 'ew$1$2');
  if (ext !== 'rs') return named;
  const code = codeOf(named, 'rs');
  return named.replace(/\b(?:([Aa]) )?Super\b(?!\()/g, (m, a, at) => (
    code.slice(at, at + m.length) !== m || code.slice(at - 2, at) === '::' ? m : `${a ? `${a}n ` : ''}EasyWriter`));
}

const git = (args, opts) => execFileSync('git', args, { cwd: ROOT, maxBuffer: 2 ** 30, ...opts });

/** Writes `paths` as they are at `commit` of `repo` into `dir`. */
function extract(repo, commit, paths, dir) {
  const tar = git(['-c', 'core.autocrlf=false', '-c', 'core.eol=lf', 'archive', commit, ...paths], { cwd: repo });
  execFileSync('tar', ['-xf', '-'], { cwd: dir, input: tar });
}

/** The crates at `commit` of `repo`, renamed and formatted → a git tree in EasyWriter's repository. */
function tree(repo, commit, dir) {
  fs.mkdirSync(dir);
  extract(repo, commit, PATHS, dir);
  const rust = [];
  for (const d of fs.readdirSync(dir, { recursive: true, withFileTypes: true })) {
    const ext = /\.(rs|toml)$/.exec(d.name)?.[1];
    if (!d.isFile() || !ext) continue;
    const file = path.join(d.parentPath, d.name);
    fs.writeFileSync(file, fromSuper(fs.readFileSync(file, 'utf8'), ext));
    if (ext === 'rs') rust.push(path.relative(dir, file));
  }
  // rustfmt orders imports by name, so the new names move them. In batches: a Windows command line holds 32,767 characters.
  for (let i = 0; i < rust.length; i += 200) {
    execFileSync('rustfmt', ['+1.96.0', '--edition', '2024', ...rust.slice(i, i + 200)], { cwd: dir, stdio: 'inherit' });
  }
  const env = { ...process.env, GIT_INDEX_FILE: `${dir}.index` };
  const store = ['-c', 'core.autocrlf=false', '-c', 'core.safecrlf=false', `--git-dir=${git(['rev-parse', '--absolute-git-dir']).toString().trim()}`,
    `--work-tree=${dir}`];
  git([...store, 'add', '-Af', '.'], { cwd: dir, env });
  return git([...store, 'write-tree'], { cwd: dir, env }).toString().trim();
}

function sync(superRepo, commit) {
  const origin = fs.readFileSync(ORIGIN, 'utf8');
  const base = SYNCED.exec(origin)?.[1];
  if (!base) throw new Error('engine/ORIGIN.md has no "Synced to Super commit" line');
  if (git(['status', '--porcelain', '--', ...PATHS, SAMPLES]).length) throw new Error('the crates or the samples have changes that are not committed');
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'engine-sync-'));
  try {
    const [from, ours, theirs] = [[superRepo, base, 'base'], [ROOT, 'HEAD', 'ours'], [superRepo, commit, 'theirs']]
      .map(([repo, at, name]) => tree(repo, at, path.join(tmp, name)));
    const kept = git(['diff', '--stat=160', from, ours]).toString();
    console.log(`EasyWriter's own edits since ${base}:\n${kept}`);
    const merge = spawnSync('git', ['merge-tree', '--write-tree', '--name-only', `--merge-base=${from}`, ours, theirs], { cwd: ROOT, encoding: 'utf8' });
    if (merge.status > 1) throw new Error(merge.stderr);
    const [merged] = merge.stdout.split('\n');
    git(['restore', `--source=${merged}`, '--staged', '--worktree', '--', ...PATHS]);
    extract(superRepo, commit, [`:(glob)${SAMPLES}/*.json`, `:(exclude,glob)${SAMPLES}/chart-*.json`], ROOT);
    git(['add', '--', SAMPLES], { stdio: 'ignore' });
    fs.writeFileSync(ORIGIN, origin.replace(SYNCED, `Synced to Super commit \`${commit}\``));
    console.log(merge.status ? `Conflicts to settle:\n${merge.stdout.split('\n').slice(1).join('\n')}` : 'Merged with no conflict.');
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [superRepo, commit] = process.argv.slice(2);
  if (!commit) {
    console.error('node scripts/engine-sync.mjs <Super\'s repository> <commit>');
    process.exit(2);
  }
  sync(superRepo, commit);
}
