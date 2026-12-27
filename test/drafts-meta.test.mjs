import { test } from 'node:test';
import assert from 'node:assert/strict';
import { defs } from '../src/app/commands/settings.mjs';
import { DEFAULT_TAGS, draftTag, draftsWithTag, projectItems, pruneMap, tagDraft, tagList } from '../src/app/drafts-meta.js';

const drafts = (...ids) => ids.map((id) => ({ id }));

test('the default tags (To do, In progress, Done) stand in for a missing key; saved tags win', () => {
  assert.deepEqual(tagList({}).map((t) => [t.name, t.color]), [['To do', '#e5e5e5'], ['In progress', '#3d99f5'], ['Done', '#62d926']]);
  assert.deepEqual(tagList({ tags: [] }), []);
});

test('a draft has its tag, or null when untagged or the tag is gone', () => {
  const s = { draftTags: { a: 'done', b: 'gone' } };
  assert.equal(draftTag(s, 'a'), DEFAULT_TAGS[2]);
  assert.equal(draftTag(s, 'b'), null);
  assert.equal(draftTag(s, 'c'), null);
  assert.deepEqual(draftsWithTag(s, drafts('a', 'b', 'c'), 'done'), drafts('a'));
  assert.deepEqual(draftsWithTag(s, drafts('a', 'b', 'c'), null), drafts('b', 'c'));
});

test('tagging sets or clears one draft and drops entries of deleted drafts or tags', () => {
  const s = { draftTags: { a: 'todo', gone: 'done', b: 'old' } };
  assert.deepEqual(tagDraft(s, drafts('a', 'b', 'c'), 'c', 'progress'), { a: 'todo', c: 'progress' });
  assert.deepEqual(tagDraft(s, drafts('a', 'b'), 'a', null), {});
  assert.deepEqual(s.draftTags, { a: 'todo', gone: 'done', b: 'old' }, 'input not mutated');
});

test('pruneMap keeps entries whose draft and target exist', () => {
  assert.deepEqual(pruneMap({ a: 'F', b: 'G', x: 'F' }, drafts('a', 'b'), [{ id: 'F' }]), { a: 'F' });
  assert.deepEqual(pruneMap(undefined, drafts('a'), [{ id: 'F' }]), {});
});

test('plans keep their tags and folders when a draft is tagged, a tag is removed and the lists are counted', async () => {
  const state = {
    drafts: drafts('a'), plans: [{ id: 'p', format: 'plan' }, { id: 'q', format: 'plan' }],
    settings: { tags: DEFAULT_TAGS, draftTags: { a: 'done', p: 'todo', q: 'done' }, folders: [{ id: 'F', name: 'Art' }], draftFolders: { p: 'F' } },
  };
  assert.deepEqual(projectItems(state).map((d) => d.id), ['p', 'q', 'a']);
  assert.deepEqual(projectItems({ drafts: drafts('a') }).map((d) => d.id), ['a'], 'before the plans are read');
  assert.deepEqual(tagDraft(state.settings, projectItems(state), 'a', null), { p: 'todo', q: 'done' });
  assert.deepEqual(pruneMap(state.settings.draftFolders, projectItems(state), state.settings.folders), { p: 'F' });
  const cmd = (id) => defs.find((d) => d.id === id);
  const saved = [];
  const ctx = { state, actions: { saveSettings: async (s) => saved.push(s) } };
  assert.deepEqual((await cmd('tags.list').run(ctx, {})).map((t) => t.drafts), [1, 0, 2]);
  assert.deepEqual((await cmd('folders.list').run(ctx, {})).map((f) => f.drafts), [1]);
  assert.deepEqual((await cmd('tags.remove').run(ctx, { tagId: 'done' })).draftIds, ['q', 'a']);
  assert.deepEqual(saved[0].draftTags, { p: 'todo' });
});
