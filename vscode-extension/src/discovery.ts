import * as path from 'node:path';
import * as fs from 'node:fs/promises';
import { homedir } from 'node:os';
import { fileURLToPath } from 'node:url';

export type Provider = 'codex' | 'copilot' | 'copilot_cli' | 'vscode_chat' | 'claude_code' | 'gemini_cli' | 'antigravity' | 'cursor' | 'windsurf' | 'open_code' | 'cline' | 'roo_code' | 'kilo_code' | 'continue' | 'pi';
export interface ApprovedSource { provider: Provider; path: string; directory: boolean; workspace_hint?: string; title_index?: string }
export interface Harness { provider: Provider; detected: boolean; roots: string[]; detail: string }
export const labels: Record<Provider, string> = {
  codex: 'OpenAI Codex', copilot: 'Copilot OTLP', copilot_cli: 'GitHub Copilot CLI',
  vscode_chat: 'VS Code Chat', claude_code: 'Claude Code', gemini_cli: 'Gemini CLI',
  antigravity: 'Google Antigravity', cursor: 'Cursor', windsurf: 'Windsurf',
  open_code: 'OpenCode', cline: 'Cline', roo_code: 'Roo Code', kilo_code: 'Kilo Code',
  continue: 'Continue', pi: 'Pi',
};

async function exists(location: string, directory = true): Promise<boolean> {
  try {
    const info = await fs.stat(location);
    return directory ? info.isDirectory() : info.isFile();
  } catch { return false; }
}

async function directories(root: string): Promise<string[]> {
  try {
    return (await fs.readdir(root, { withFileTypes: true }))
      .filter(entry => entry.isDirectory() && !entry.isSymbolicLink())
      .map(entry => path.join(root, entry.name));
  } catch { return []; }
}

async function workspaceHint(storage: string): Promise<string | undefined> {
  // VS Code's workspace.json contains only the workspace/folder identifier.
  const file = path.join(storage, 'workspace.json');
  try {
    if ((await fs.stat(file)).size > 64 * 1024) return undefined;
    const value = JSON.parse(await fs.readFile(file, 'utf8'));
    const uri = value.folder || value.workspace;
    return typeof uri === 'string' && uri.startsWith('file:') ? fileURLToPath(uri) : undefined;
  } catch { return undefined; }
}

export async function discoverHarnesses(userDirectory?: string, home = homedir()): Promise<{ sources: ApprovedSource[]; harnesses: Harness[] }> {
  const sources: ApprovedSource[] = [];
  const harnesses = new Map<Provider, Harness>();
  const detected = (provider: Provider, root: string, detail: string) => {
    const existing = harnesses.get(provider);
    if (existing) {
      if (!existing.roots.includes(root)) existing.roots.push(root);
    } else harnesses.set(provider, { provider, detected: true, roots: [root], detail });
  };
  const addStore = async (provider: Provider, root: string, detail: string, extras: Partial<ApprovedSource> = {}) => {
    if (!await exists(root)) return;
    detected(provider, root, detail);
    if (!sources.some(source => source.provider === provider && source.path === root)) sources.push({ provider, path: root, directory: true, ...extras });
  };
  const customHome = home !== homedir();
  const config = customHome ? path.join(home, '.config') : process.platform === 'win32' ? process.env.APPDATA || path.join(home, 'AppData', 'Roaming')
    : process.platform === 'darwin' ? path.join(home, 'Library', 'Application Support')
    : process.env.XDG_CONFIG_HOME || path.join(home, '.config');
  const data = (!customHome && process.env.XDG_DATA_HOME) || path.join(home, '.local', 'share');
  const codex = (!customHome && process.env.CODEX_HOME) || path.join(home, '.codex');
  const claude = (!customHome && process.env.CLAUDE_CONFIG_DIR) || path.join(home, '.claude');
  const copilot = (!customHome && process.env.COPILOT_HOME) || path.join(home, '.copilot');
  const gemini = path.join(home, '.gemini');

  for (const [provider, root, detail] of [
    ['codex', codex, 'Codex rollout adapter'],
    ['claude_code', claude, 'Claude JSONL transcript adapter'],
    ['copilot_cli', copilot, 'Copilot CLI event adapter'],
  ] as const) if (await exists(root)) detected(provider, root, detail);

  for (const name of ['sessions', 'archived_sessions']) {
    await addStore('codex', path.join(codex, name), 'Codex rollout adapter', { title_index: path.join(codex, 'session_index.jsonl') });
  }
  await addStore('claude_code', path.join(claude, 'projects'), 'Claude JSONL transcript adapter');
  await addStore('copilot_cli', path.join(copilot, 'session-state'), 'Copilot CLI event adapter');
  if (await exists(path.join(gemini, 'settings.json'), false) || await exists(path.join(gemini, 'tmp'))) {
    detected('gemini_cli', gemini, 'Gemini saved-session adapter');
  }
  for (const project of await directories(path.join(gemini, 'tmp'))) {
    await addStore('gemini_cli', path.join(project, 'chats'), 'Gemini saved-session adapter');
  }
  await addStore('antigravity', path.join(gemini, 'antigravity', 'conversations'), 'Protobuf conversations · metadata only');

  // Search only the standard editor User stores and their chatSessions
  // subdirectories. Do not traverse arbitrary workspace-storage contents.
  const editorUsers = new Set([
    ...(userDirectory ? [userDirectory] : []),
    ...['Code', 'Code - Insiders', 'Code - OSS', 'VSCodium'].map(name => path.join(config, name, 'User')),
    path.join(home, 'snap', 'code', 'current', '.config', 'Code', 'User'),
  ]);
  const taskStores: [Provider, string, string][] = [
    ['cline','saoudrizwan.claude-dev','Cline task records · metadata only'],
    ['roo_code','rooveterinaryinc.roo-cline','Roo Code task records · metadata only'],
    ['kilo_code','kilocode.kilo-code','Kilo Code task records · metadata only'],
  ];
  for (const user of editorUsers) {
    if (!await exists(user)) continue;
    detected('vscode_chat', user, 'Saved VS Code chat history adapter');
    for (const workspace of await directories(path.join(user, 'workspaceStorage'))) {
      const chats = path.join(workspace, 'chatSessions');
      if (await exists(chats)) await addStore('vscode_chat', chats, 'Saved VS Code chat history adapter', { workspace_hint: await workspaceHint(workspace) });
    }
    const globalStorage = path.join(user,'globalStorage');
    await addStore('vscode_chat', path.join(globalStorage,'chatSessions'), 'Saved VS Code chat history adapter');
    const copilotStorage = path.join(globalStorage,'github.copilot-chat');
    if (await exists(copilotStorage)) {
      detected('copilot', copilotStorage, 'OTLP JSON exports supported; private debug/SQLite stores not decoded');
    }
    for (const [provider, extension, detail] of taskStores) await addStore(provider, path.join(globalStorage,extension,'tasks'),detail);
  }
  // These proprietary/credential-bearing databases are detected only as
  // harness stores. Never inspect the database or invent session rows.
  for (const [provider, root, detail] of [
    ['cursor', path.join(config,'Cursor','User'), 'Local database format unavailable'],
    ['windsurf', path.join(config,'Windsurf','User'), 'Local database format unavailable'],
    ['open_code', path.join(data,'opencode'), 'Local database format unavailable'],
  ] as const) if (await exists(root)) detected(provider, root, detail);
  await addStore('continue',path.join(home,'.continue','sessions'),'Saved sessions · metadata only');
  await addStore('pi',path.join(home,'.pi','agent','sessions'),'Saved sessions · metadata only');
  return { sources, harnesses: [...harnesses.values()] };
}
