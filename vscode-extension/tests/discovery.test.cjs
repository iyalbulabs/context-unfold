const assert = require('node:assert/strict');
const { test } = require('node:test');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { discoverHarnesses } = require('../dist/host/discovery.js');

test('discovers known agent session roots without whole-home scanning', async () => {
  const home = await fs.mkdtemp(path.join(os.tmpdir(), 'context-unfold-harnesses-'));
  try {
    for (const directory of ['.codex/sessions', '.claude/projects', '.copilot/session-state', '.gemini/tmp/project/chats', '.gemini/antigravity/conversations', '.config/Code/User/workspaceStorage/hash/chatSessions', 'unrelated/secrets']) {
      await fs.mkdir(path.join(home,directory), {recursive:true});
    }
    const output = await discoverHarnesses(path.join(home,'.config/Code/User'),home);
    const providers = new Set(output.sources.map(source=>source.provider));
    for (const provider of ['codex','claude_code','copilot_cli','gemini_cli','antigravity','vscode_chat']) assert.ok(providers.has(provider),provider);
    assert.ok(output.sources.every(source=>!source.path.includes('unrelated')));
    assert.equal(output.sources.filter(source=>source.provider==='vscode_chat').length,1);
  } finally { await fs.rm(home,{recursive:true,force:true}); }
});
