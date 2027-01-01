'use strict';

const assert = require('node:assert/strict');
const path = require('node:path');
const { test } = require('node:test');
const { startBackend } = require('./backend');

test('extension backend launches the bundled debugger and restricts API routes', async () => {
    const root = path.resolve(__dirname, '..');
    const binary = process.env.CONTEXT_UNFOLD_BIN || path.join(root, 'target', 'debug',
        process.platform === 'win32' ? 'context-unfold.exe' : 'context-unfold');
    const backend = startBackend(binary, [
        path.join(root, 'tests', 'fixtures', 'workspace'),
        path.join(root, 'tests', 'fixtures', 'demo-session.jsonl'),
    ]);
    try {
        const catalog = await backend.request('/api/catalog');
        assert.equal(catalog.workspaces.length, 1);
        assert.equal(catalog.sessions.length, 1);
        const session = await backend.request('/api/session/0');
        assert.equal(session.usage[0].input_tokens, 1240);
        const preview = await backend.request('/api/session/0/preview/1');
        assert.equal(preview.text, 'hello world');
        await assert.rejects(backend.request('/api/session/0/../../catalog'), /Unsupported evidence route/);
        await assert.rejects(backend.request('http://example.com'), /Unsupported evidence route/);
        await assert.rejects(backend.request('/api/session/10'), /404/);
    } finally {
        backend.stop();
    }
});
