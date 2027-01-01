// Optional real-browser integration test using Chrome's built-in DevTools
// protocol. Run after cargo build --locked. Node 22+ and Chrome are required.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const profile = await mkdtemp(join(tmpdir(), 'context-unfold-browser-'));
const server = spawn(process.env.CONTEXT_UNFOLD_BIN || './target/debug/context-unfold', [
  'serve', 'tests/fixtures/workspace', '--workspace', 'tests/fixtures',
  'tests/fixtures/demo-session.jsonl',
], { stdio: ['ignore', 'pipe', 'inherit'] });
let chrome;
let socket;

async function waitFor(predicate, description) {
  for (let attempt = 0; attempt < 100; attempt++) {
    const value = await predicate();
    if (value) return value;
    await delay(100);
  }
  throw new Error('Timed out: ' + description);
}

try {
  let output = '';
  server.stdout.on('data', chunk => { output += chunk; });
  const url = await waitFor(() => output.match(/http:\/\/127\.0\.0\.1:\d+\//)?.[0], 'local server');
  const chromeArgs = [
    '--headless', '--disable-gpu', '--disable-background-networking',
    '--disable-component-update', '--no-first-run',
    '--remote-debugging-port=0', '--user-data-dir=' + profile,
    'about:blank',
  ];
  if (process.env.CHROME_NO_SANDBOX === '1') chromeArgs.unshift('--no-sandbox');
  chrome = spawn(process.env.CHROME_BIN || 'google-chrome', chromeArgs, { stdio: 'ignore' });
  const port = await waitFor(async () => {
    try {
      return (await readFile(join(profile, 'DevToolsActivePort'), 'utf8')).split('\n')[0];
    } catch {
      return null;
    }
  }, 'Chrome debugging endpoint');
  const pages = await (await fetch('http://127.0.0.1:' + port + '/json/list')).json();
  socket = new WebSocket(pages.find(page => page.type === 'page').webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  let nextId = 0;
  const pending = new Map();
  const errors = [];
  socket.onmessage = event => {
    const message = JSON.parse(event.data);
    if (message.id) {
      const call = pending.get(message.id);
      pending.delete(message.id);
      if (message.error) call.reject(message.error);
      else call.resolve(message.result);
    } else if (message.method === 'Runtime.exceptionThrown') {
      errors.push(message.params.exceptionDetails.text);
    }
  };
  function send(method, params = {}) {
    return new Promise((resolve, reject) => {
      const id = ++nextId;
      pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params }));
    });
  }
  async function evaluate(expression) {
    const response = await send('Runtime.evaluate', {
      expression, returnByValue: true, awaitPromise: true,
    });
    if (response.exceptionDetails) throw new Error(response.exceptionDetails.text);
    return response.result.value;
  }
  const wait = expression => waitFor(() => evaluate(expression), expression);

  await send('Runtime.enable');
  await send('Page.enable');
  await send('Page.navigate', { url });
  await wait("document.querySelectorAll('#graph .node').length >= 3");
  assert.match(await evaluate("document.querySelector('#estimated').textContent"), /^\d/);
  assert.equal(await evaluate("document.querySelector('#workspace').options.length"), 2);

  await evaluate("document.querySelector('#workspace').value='1';document.querySelector('#workspace').dispatchEvent(new Event('change'))");
  await wait("![...document.querySelectorAll('#graph .node')].some(n=>n.textContent.includes('example'))");
  await evaluate("document.querySelector('#workspace').value='0';document.querySelector('#workspace').dispatchEvent(new Event('change'))");
  await wait("document.querySelectorAll('#graph .node').length >= 3");

  await evaluate("[...document.querySelectorAll('#graph .node')].find(n=>n.textContent.includes('AGENTS.md')).click()");
  await evaluate("[...document.querySelectorAll('#inspector button')].find(n=>n.textContent.includes('Show source')).click()");
  await wait("document.querySelector('#inspector pre')?.textContent.includes('Synthetic workspace')");

  await evaluate("document.querySelector('#session').value='0';document.querySelector('#session').dispatchEvent(new Event('change'))");
  await wait("document.querySelector('#view-title').textContent === 'Observed session actions'");
  assert.equal(await evaluate("document.querySelectorAll('#graph .edge').length"), 2);
  await evaluate("[...document.querySelectorAll('#timeline button')].find(n=>n.textContent.startsWith('Usage event')).click()");
  assert.equal(await evaluate("document.querySelector('#reported').textContent"), '1,240');

  await evaluate("[...document.querySelectorAll('#timeline button')].find(n=>n.textContent.startsWith('Turn 2')).click();document.querySelector('#compare').click()");
  await wait("document.querySelector('#graph').textContent.includes('Previous-turn actions')");
  await evaluate("[...document.querySelectorAll('#graph .node')].find(n=>n.textContent.includes('example_tool')).click()");
  await evaluate("[...document.querySelectorAll('#inspector button')].find(n=>n.textContent.includes('Show source')).click()");
  await wait("document.querySelector('#inspector pre')?.textContent.includes('Text measurement')");
  assert.match(await evaluate("document.querySelector('#estimated').textContent"), /^\d/);
  assert.deepEqual(errors, []);
  console.log('Browser smoke passed.');
} finally {
  socket?.close();
  chrome?.kill();
  server.kill();
  await delay(300);
  await rm(profile, { recursive: true, force: true }).catch(() => {});
}
