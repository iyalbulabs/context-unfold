const assert = require('node:assert/strict');
const { test } = require('node:test');
const { join, resolve } = require('node:path');
const { WorkerClient } = require('../dist/host/worker.js');

test('v0.3 worker discovers, pages, counts and links authorized sessions', async () => {
  const root = resolve(__dirname, '../..');
  const fixture = join(root, 'tests', 'fixtures');
  const binary = process.env.CONTEXT_UNFOLD_BIN || join(root, 'target', 'debug', process.platform === 'win32' ? 'context-unfold.exe' : 'context-unfold');
  const worker = new WorkerClient(binary);
  const parent = join(fixture, 'demo-session.jsonl');
  const child = join(fixture, 'demo-child.jsonl');
  const copilot = join(fixture, 'copilot-otlp.json');
  const workspace = join(fixture, 'workspace');
  try {
    const catalog = await worker.request({ operation: 'discover', workspaces: [workspace], sources: [
      { provider: 'codex', path: parent, directory: false },
      { provider: 'codex', path: child, directory: false },
      { provider: 'copilot', path: copilot, directory: false },
    ] });
    assert.equal(catalog.sessions.length, 3);
    assert.equal(catalog.sessions.find(session => session.id === 'synthetic-child').parent_id, 'synthetic-demo');
    await assert.rejects(worker.request({ operation: 'open', path: '/unapproved.jsonl' }));
    const capture = await worker.request({ operation: 'open', path: parent, workspace, encoding: 'o200k_base' });
    assert.equal(capture.page.stats.turns.count, 2);
    assert.equal(capture.page.stats.tool_calls.count, 3);
    assert.equal(capture.page.stats.agents.count, 1);
    assert.ok(capture.page.stats.instructions.count >= 1);
    assert.ok(capture.page.stats.tool_calls.known_tokens > 0);
    const branch = capture.page.cards.find(card => card.spawn);
    assert.equal(branch.child_id, 'synthetic-child');
    const nested = await worker.request({ operation: 'child', path: parent, child: branch.child_id });
    assert.equal(nested.session.path, child);
    assert.equal(nested.page.stats.turns.count, 1);
    assert.equal(nested.page.stats.tool_calls.count, 1);
    const filtered = await worker.request({ operation: 'page', path: parent, scope: 'Turn 1', filter: 'tool_calls', offset: 0 });
    assert.equal(filtered.total, 2);
    assert.equal(filtered.stats.turns.count, 1);
    const result = capture.page.cards.find(card => card.preview === 'hello world');
    assert.equal((await worker.request({ operation: 'preview', path: parent, card: result.id })).text, 'hello world');
    const linked = await worker.request({ operation: 'page', path: parent, scope: 'all', filter: 'id:' + result.id, offset: 0 });
    assert.equal(linked.total, 1);
    const otlp = await worker.request({ operation: 'open', path: copilot });
    assert.equal(otlp.page.stats.tool_calls.count, 1);
    const spawn = otlp.page.cards.find(card => card.spawn);
    const nestedOtlp = await worker.request({ operation: 'child', path: copilot, child: spawn.child_id });
    assert.equal(nestedOtlp.page.stats.tool_calls.count, 1);
    assert.equal(otlp.page.cards.find(card => card.usage).usage.cached, 30);
    const baseline = await worker.request({ operation: 'baseline', workspace });
    assert.equal(baseline.session.coverage, 'configured');
    assert.ok(baseline.page.stats.instructions.count >= 1);
  } finally { worker.dispose(); }
});

test('large fixture exposes bounded incremental pages and deterministic totals', async () => {
  const fs = require('node:fs/promises');
  const os = require('node:os');
  const root = resolve(__dirname, '../..');
  const directory = await fs.mkdtemp(join(os.tmpdir(), 'context-unfold-large-'));
  const path = join(directory, 'large.jsonl');
  const records = [{ type: 'session_meta', payload: { id: 'synthetic-large' } },
    { type: 'event_msg', payload: { type: 'task_started' } },
    { type: 'turn_context', payload: { model: 'gpt-5' } }];
  for (let index = 0; index < 2500; index++) {
    records.push({ type: 'response_item', payload: { type: 'function_call', call_id: 'call-' + index, name: 'read_file', arguments: 'hello world' } });
    records.push({ type: 'response_item', payload: { type: 'function_call_output', call_id: 'call-' + index, output: 'hello world' } });
  }
  await fs.writeFile(path, records.map(record => JSON.stringify(record)).join('\n') + '\n');
  const worker = new WorkerClient(process.env.CONTEXT_UNFOLD_BIN || join(root, 'target', 'debug', 'context-unfold'));
  try {
    await worker.request({ operation: 'discover', sources: [{ provider: 'codex', path, directory: false }], workspaces: [] });
    const start = performance.now();
    const capture = await worker.request({ operation: 'open', path });
    console.log('Synthetic 5,000-action first page: ' + Math.round(performance.now() - start) + ' ms');
    assert.equal(capture.page.cards.length, 60);
    assert.equal(capture.page.stats.tool_calls.count, 2500);
    assert.equal(capture.page.stats.tool_calls.known_tokens, 5000);
    assert.equal(capture.page.total, 5001);
    const next = await worker.request({ operation: 'page', path, scope: 'all', filter: '', offset: capture.page.next });
    assert.equal(next.cards.length, 60);
    assert.equal(next.stats.tool_calls.count, 2500);
    assert.notEqual(next.cards[0].id, capture.page.cards[0].id);
    const repeated = await worker.request({ operation: 'open', path });
    assert.deepEqual(repeated.page, capture.page);
  } finally {
    worker.dispose();
    await fs.rm(directory, { recursive: true, force: true });
  }
});

test('metadata-linked child and grandchild are available within the parent even without spawn records', async () => {
  const fs = require('node:fs/promises');
  const os = require('node:os');
  const directory = await fs.mkdtemp(join(os.tmpdir(), 'context-unfold-tree-'));
  const root = resolve(__dirname, '../..');
  const worker = new WorkerClient(process.env.CONTEXT_UNFOLD_BIN || join(root, 'target', 'debug', 'context-unfold'));
  try {
    const sessions = [['parent', null], ['child', 'parent'], ['grandchild', 'child']];
    const sources = [];
    for (const [id, parent] of sessions) {
      const path = join(directory, id + '.jsonl');
      await fs.writeFile(path, JSON.stringify({type:'session_meta',payload:{id,thread_source:parent?'subagent':'user',parent_thread_id:parent}})+'\n');
      sources.push({provider:'codex',path,directory:false});
    }
    await worker.request({operation:'discover',sources,workspaces:[]});
    const parent = await worker.request({operation:'open',path:sources[0].path});
    assert.equal(parent.page.child_spend[0].id,'child');
    assert.equal(parent.page.child_spend[0].children[0].id,'grandchild');
    const child = await worker.request({operation:'child',path:sources[0].path,child:'child'});
    assert.equal(child.page.child_spend[0].id,'grandchild');
    assert.equal((await worker.request({operation:'child',path:sources[0].path,child:'grandchild'})).unavailable,true);
  } finally { worker.dispose(); await fs.rm(directory,{recursive:true,force:true}); }
});
