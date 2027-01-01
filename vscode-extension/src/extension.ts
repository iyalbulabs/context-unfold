import * as vscode from 'vscode';
import * as path from 'node:path';
import * as fs from 'node:fs/promises';
import { randomBytes } from 'node:crypto';
import { homedir } from 'node:os';
import { WorkerClient } from './worker';

import { discoverHarnesses, labels, type Provider, type ApprovedSource, type Harness } from './discovery';

interface Session { provider: Provider; id: string; title: string; path: string; workspace: string | null; modified_ms: number | null; created_ms: number | null; created_source: string; coverage: string; parent_id: string | null; origin: string }
interface Catalog { sessions: Session[]; issues: string[] }
type Node = { type: 'provider'; provider: Provider } | { type: 'session'; session: Session } | { type: 'notice'; label: string };

function originLabel(origin: string) {
  return ({user:'User',guardian_review:'Guardian review',subagent:'Subagent',top_level:'Top-level session',chat:'Saved chat',imported:'Imported',unknown:'Origin unknown'} as Record<string,string>)[origin] || 'Origin unknown';
}

class SessionTree implements vscode.TreeDataProvider<Node> {
  private changes = new vscode.EventEmitter<Node | undefined>();
  readonly onDidChangeTreeData = this.changes.event;
  catalog: Catalog = { sessions: [], issues: [] };
  harnesses: Harness[] = [];
  loading = true;
  hideBackground = false;

  update(catalog: Catalog, harnesses: Harness[] = this.harnesses) {
    this.catalog = catalog; this.harnesses = harnesses; this.loading = false;
    this.changes.fire(undefined);
  }

  toggleBackground(): boolean {
    this.hideBackground = !this.hideBackground;
    this.changes.fire(undefined);
    return this.hideBackground;
  }

  private isBackground(session: Session): boolean {
    return session.origin === 'subagent' || session.origin === 'guardian_review';
  }

  getChildren(node?: Node): Node[] {
    if (!node) {
      const providers = new Set([...this.harnesses.map(harness => harness.provider), ...this.catalog.sessions.map(session => session.provider)]);
      if (!providers.size) return [{ type: 'notice', label: this.loading ? 'Discovering local sessions…' : 'No local session records found' }];
      const newest = (provider: Provider) => this.catalog.sessions.find(session => session.provider === provider)?.created_ms ?? -1;
      return [
        ...[...providers].sort((a,b)=>newest(b)-newest(a)||labels[a].localeCompare(labels[b])).map(provider=>({type:'provider' as const,provider})),
        ...this.catalog.issues.map(label=>({type:'notice' as const,label})),
      ];
    }
    if (node.type === 'provider') {
      const all = this.catalog.sessions.filter(session => session.provider === node.provider);
      const matches = this.hideBackground ? all.filter(session => !this.isBackground(session)) : all;
      if (matches.length) return matches.map(session => ({ type: 'session', session }));
      if (all.length && this.hideBackground) return [{ type: 'notice', label: `${all.length} background subagent/review sessions hidden` }];
      return [{ type: 'notice', label: this.harnesses.find(harness => harness.provider === node.provider)?.detail || 'No records found' }];
    }
    return [];
  }

  getTreeItem(node: Node): vscode.TreeItem {
    if (node.type === 'provider') {
      const harness = this.harnesses.find(item => item.provider === node.provider);
      const item = new vscode.TreeItem(labels[node.provider], node.provider === 'codex' ? vscode.TreeItemCollapsibleState.Expanded : vscode.TreeItemCollapsibleState.Collapsed);
      item.id = 'harness:' + node.provider;
      const all = this.catalog.sessions.filter(session => session.provider === node.provider);
      const subagents = all.filter(session => session.origin === 'subagent').length;
      const reviews = all.filter(session => session.origin === 'guardian_review').length;
      const primary = all.length - subagents - reviews;
      const users = all.filter(session => session.origin === 'user').length;
      const other = primary-users;
      if (subagents || reviews) {
        if (this.hideBackground) {
          item.description = `${primary} top-level (${subagents + reviews} hidden)`;
        } else {
          const parts = [`${users} user`];
          if(other) parts.push(`${other} other`);
          if (subagents) parts.push(`${subagents} subagent`);
          if (reviews) parts.push(`${reviews} review`);
          item.description = parts.join(' · ');
        }
      } else {
        item.description = `${all.length} session${all.length === 1 ? '' : 's'}`;
      }
      item.tooltip = (harness?.detail || 'Imported evidence') + (harness?.roots.length ? '\n' + harness.roots.join('\n') : '');
      item.iconPath = new vscode.ThemeIcon('terminal');
      return item;
    }
    if (node.type === 'notice') {
      const item = new vscode.TreeItem(node.label);
      item.tooltip = node.label; item.iconPath = new vscode.ThemeIcon('info'); return item;
    }
    const session = node.session;
    const item = new vscode.TreeItem(session.title);
    item.id = session.path;
    const created = session.created_ms != null ? new Date(session.created_ms).toLocaleString() : 'Creation unknown';
    const origin = originLabel(session.origin);
    item.description = origin + ' · ' + created + (session.workspace ? ' · ' + path.basename(session.workspace) : '');
    item.tooltip = [session.path, 'Created: ' + created + ' (' + session.created_source + ')', 'Origin: ' + origin, session.coverage, session.workspace || 'Workspace unavailable'].join('\n');
    item.iconPath = new vscode.ThemeIcon(session.origin === 'guardian_review' ? 'shield' : session.origin === 'subagent' ? 'git-branch' : 'comment-discussion');
    item.command = { command: 'contextUnfold.open', title: 'Open Session', arguments: [session] };
    return item;
  }

  dispose() { this.changes.dispose(); }
}

export function activate(context: vscode.ExtensionContext) {
  const executable = process.platform === 'win32' ? 'context-unfold.exe' : 'context-unfold';
  const worker = new WorkerClient(vscode.Uri.joinPath(context.extensionUri, 'bin', executable).fsPath);
  const tree = new SessionTree();
  const view = vscode.window.createTreeView('contextUnfold.sessions', { treeDataProvider: tree, showCollapseAll: true });
  context.subscriptions.push(worker, tree, view);
  let sources = [...context.globalState.get<ApprovedSource[]>('additionalSources.v4', []), ...context.workspaceState.get<ApprovedSource[]>('approvedSources.v3', [])];
  let demoSources: ApprovedSource[] = [];
  let panel: vscode.WebviewPanel | undefined;
  let selected: Session | undefined;
  let baselineWorkspace: string | undefined;
  let encodingOverride: string | null | undefined;
  let selectedPayload: any;
  let generation = 0;
  let ready = false;
  const allowedDocuments = new Set<string>();
  const workspacePaths = () => (vscode.workspace.workspaceFolders || []).filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath);
  const inventoryHome = () => vscode.workspace.getConfiguration('contextUnfold').get<string>('codexHome', '') ||
    (vscode.workspace.getConfiguration('contextUnfold').get<boolean>('autoDiscover', true) ? process.env.CODEX_HOME || path.join(homedir(), '.codex') : null);
  const configuredEncoding = () => {
    const value = vscode.workspace.getConfiguration('contextUnfold').get<string>('encoding', 'auto');
    return value === 'auto' ? null : value;
  };
  const activeEncoding = () => encodingOverride !== undefined ? encodingOverride : configuredEncoding();

  async function refresh() {
    const automatic = vscode.workspace.getConfiguration('contextUnfold').get<boolean>('autoDiscover', true)
      ? await discoverHarnesses(path.dirname(path.dirname(context.globalStorageUri.fsPath)))
      : { sources: [], harnesses: [] };
    const catalog = await worker.request({ operation: 'discover', sources: [...automatic.sources, ...sources, ...demoSources], workspaces: [...workspacePaths(), ...(demoSources.length ? [vscode.Uri.joinPath(context.extensionUri, "demo", "workspace").fsPath] : [])] }) as Catalog;
    tree.update(catalog, automatic.harnesses);
    if (selected) {
      const replacement = catalog.sessions.find(session => session.path === selected?.path);
      if (replacement) await open(replacement);
      else { selected = undefined; selectedPayload = undefined; panel?.webview.postMessage({ type: 'error', error: 'Selected session is unavailable.' }); }
    }
  }

  async function createPanel() {
    if (panel) { panel.reveal(vscode.ViewColumn.Active); return panel; }
    const root = vscode.Uri.joinPath(context.extensionUri, 'dist', 'editor');
    const html = await fs.readFile(vscode.Uri.joinPath(root, 'index.html').fsPath, 'utf8');
    const created = vscode.window.createWebviewPanel('contextUnfold.editor', 'Context Unfold', vscode.ViewColumn.Active,
      { enableScripts: true, retainContextWhenHidden: true, localResourceRoots: [root] });
    panel = created; ready = false;
    created.onDidDispose(() => { if (panel === created) { panel = undefined; ready = false; selected = undefined; baselineWorkspace = undefined; generation++; allowedDocuments.clear(); } });
    created.webview.onDidReceiveMessage(async (message: any) => {
      if (message?.type === 'encoding') {
        if (['auto','o200k_base','cl100k_base'].includes(message.value)) {
          encodingOverride = message.value === 'auto' ? null : message.value;
          if (selected) await open(selected, encodingOverride);
          else if (baselineWorkspace) await openBaseline(baselineWorkspace);
        }
        return;
      }
      if (message?.type === 'ready') {
        ready = true;
        if (selectedPayload) created.webview.postMessage(selectedPayload);
        return;
      }
      if (message?.type !== 'request' || !Number.isSafeInteger(message.id) || !allowedDocuments.has(message.path)) return;
      const current = generation;
      try {
        const operation = message.operation;
        if (!['page', 'preview', 'child'].includes(operation)) throw new Error('Unsupported operation');
        const data = await worker.request({
          operation, path: message.path, branch: message.branch ?? null, scope: message.scope ?? 'all',
          filter: message.filter ?? '', offset: message.offset ?? 0, card: message.card, child: message.child, encoding: activeEncoding(),
        });
        if (current !== generation) throw new Error('Selection changed');
        if (operation === 'child' && data?.session?.path) allowedDocuments.add(data.session.path);
        await created.webview.postMessage({ type: 'response', id: message.id, data });
      } catch (error) {
        await created.webview.postMessage({ type: 'response', id: message.id, error: String(error) });
      }
    });
    const nonce = randomBytes(24).toString('base64');
    const csp = "default-src 'none'; script-src 'nonce-" + nonce + "'; style-src " + created.webview.cspSource + " 'unsafe-inline'; img-src " + created.webview.cspSource + "; connect-src 'none'";
    created.webview.html = html.replace('<head>', '<head><meta http-equiv="Content-Security-Policy" content="' + csp + '">')
      .replace(/(src|href)="\.\/([^"]+)"/g, (_, attr: string, relative: string) =>
        attr + '="' + created.webview.asWebviewUri(vscode.Uri.joinPath(root, ...relative.split('/'))) + '"')
      .replace('<script ', '<script nonce="' + nonce + '" ');
    return created;
  }

  async function open(session: Session, override?: string | null) {
    if (!tree.catalog.sessions.some(item => item.path === session.path)) throw new Error('Session was not discovered');
    const current = ++generation;
    const selectedEncoding = override === undefined ? activeEncoding() : override;
    selected = session;
    baselineWorkspace = undefined;
    selectedPayload = undefined;
    allowedDocuments.clear();
    const editor = await createPanel();
    editor.title = 'Context Unfold: ' + session.title;
    editor.webview.postMessage({ type: 'loading' });
    const folders = workspacePaths();
    const workspace = session.id === "synthetic-demo" ? vscode.Uri.joinPath(context.extensionUri, "demo", "workspace").fsPath : folders.find(folder => session.workspace && (session.workspace === folder || session.workspace.startsWith(folder + path.sep))) || null;
    try {
      const data = await worker.request({ operation: 'open', path: session.path, workspace,
        codex_home: session.id === "synthetic-demo" ? null : inventoryHome(), encoding: selectedEncoding });
      if (current !== generation) return;
      allowedDocuments.add(session.path);
      selectedPayload = { type: 'session', data: {...data, encoding: selectedEncoding} };
    } catch (error) {
      if (current !== generation) return;
      selectedPayload = { type: 'error', error: String(error) };
    }
    if (ready) editor.webview.postMessage(selectedPayload);
  }

  async function openBaseline(workspace: string) {
    selected = undefined; baselineWorkspace = workspace; selectedPayload = undefined; allowedDocuments.clear();
    const current = ++generation;
    const selectedEncoding = activeEncoding();
    const editor = await createPanel();
    editor.title = 'Context Unfold: Current baseline';
    editor.webview.postMessage({ type: 'loading' });
    const data = await worker.request({ operation: 'baseline', workspace,
      codex_home: inventoryHome(), encoding: selectedEncoding });
    if (current !== generation) return;
    allowedDocuments.add(workspace);
    selectedPayload = { type: 'session', data: { ...data, encoding: selectedEncoding } };
    if (ready) editor.webview.postMessage(selectedPayload);
  }

  function register(id: string, handler: (...args: any[]) => Promise<unknown>) {
    context.subscriptions.push(vscode.commands.registerCommand(id, async (...args) => {
      try { return await handler(...args); }
      catch (error) { vscode.window.showErrorMessage('Context Unfold: ' + String(error)); }
    }));
  }
  register('contextUnfold.baseline', async () => {
    const folders = workspacePaths();
    const workspace = folders.length === 1 ? folders[0] : await vscode.window.showQuickPick(folders, { placeHolder: 'Choose a workspace' });
    if (!workspace) return;
    await openBaseline(workspace);
  });
  register('contextUnfold.toggleBackgroundSessions', async () => {
    const hidden = tree.toggleBackground();
    view.message = hidden ? 'Showing user & top-level sessions only' : undefined;
  });
  register('contextUnfold.refresh', refresh);
  register('contextUnfold.open', async (session?: Session) => {
    if (session) return open(session);
    const picked = await vscode.window.showQuickPick(tree.catalog.sessions.map(item => ({ label: item.title, description: labels[item.provider] + ' · ' + (item.created_ms != null ? new Date(item.created_ms).toLocaleString() : 'Creation unknown'), detail: item.path, item })));
    if (picked) await open(picked.item);
  });
  async function approve(directory: boolean) {
    const provider = await vscode.window.showQuickPick((['codex','copilot','copilot_cli','vscode_chat','claude_code','gemini_cli','antigravity'] as Provider[]).map(provider => ({label: labels[provider], provider})), { placeHolder: 'Choose evidence provider' });
    if (!provider) return;
    const files = await vscode.window.showOpenDialog({ canSelectFiles: !directory, canSelectFolders: directory, canSelectMany: true,
      filters: directory ? undefined : { Records: provider.provider === 'antigravity' ? ['pb'] : ['jsonl','json'] }, openLabel: 'Add local evidence' });
    if (!files?.length) return;
    for (const file of files) {
      if (!sources.some(source => source.path === file.fsPath && source.provider === provider.provider)) sources.push({ provider: provider.provider, path: file.fsPath, directory });
    }
    await context.globalState.update('additionalSources.v4', sources); await context.workspaceState.update('approvedSources.v3', []);
    await refresh();
  }
  register('contextUnfold.addFile', () => approve(false));
  register('contextUnfold.addRoot', () => approve(true));
  register('contextUnfold.clear', async () => {
    sources = []; demoSources = []; selected = undefined; panel?.dispose();
    await context.globalState.update('additionalSources.v4', sources); await context.workspaceState.update('approvedSources.v3', []); await refresh();
  });
  register('contextUnfold.demo', async () => {
    const root = vscode.Uri.joinPath(context.extensionUri, 'demo').fsPath;
    demoSources = [
      { provider: 'codex', path: path.join(root, 'demo-session.jsonl'), directory: false },
      { provider: 'codex', path: path.join(root, 'demo-child.jsonl'), directory: false },
      { provider: 'copilot', path: path.join(root, 'copilot-otlp.json'), directory: false },
    ];
    selected = undefined;
    await refresh();
    const demo = tree.catalog.sessions.find(session => session.id === 'synthetic-demo');
    if (demo) await open(demo);
  });
  context.subscriptions.push(vscode.workspace.onDidChangeConfiguration(event => { if (event.affectsConfiguration('contextUnfold.autoDiscover')) void refresh().catch(error => tree.update({sessions:[],issues:[String(error)]})); }));
  void refresh().catch(error => tree.update({ sessions: [], issues: [String(error)] }));
}
