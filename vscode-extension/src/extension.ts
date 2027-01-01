import * as vscode from 'vscode';
import * as path from 'node:path';
import * as fs from 'node:fs/promises';
import { randomBytes } from 'node:crypto';
import { WorkerClient } from './worker';

import { discoverHarnesses, labels, type Provider, type ApprovedSource, type Harness } from './discovery';

interface Session { provider: Provider; id: string; title: string; path: string; workspace: string | null; modified_ms: number | null; created_ms: number | null; created_source: string; coverage: string; parent_id: string | null }
interface Catalog { sessions: Session[]; issues: string[] }
type Node = { type: 'all' } | { type: 'harnesses' } | { type: 'provider'; provider: Provider } | { type: 'session'; session: Session } | { type: 'notice'; label: string };

class SessionTree implements vscode.TreeDataProvider<Node> {
  private changes = new vscode.EventEmitter<Node | undefined>();
  readonly onDidChangeTreeData = this.changes.event;
  catalog: Catalog = { sessions: [], issues: [] };
  harnesses: Harness[] = [];
  loading = true;

  update(catalog: Catalog, harnesses: Harness[] = this.harnesses) {
    this.catalog = catalog; this.harnesses = harnesses; this.loading = false;
    this.changes.fire(undefined);
  }

  getChildren(node?: Node): Node[] {
    if (!node) return [
      { type: 'all' }, { type: 'harnesses' },
      ...this.catalog.issues.map(label => ({ type: 'notice' as const, label })),
    ];
    if (node.type === 'all') return this.catalog.sessions.length
      ? this.catalog.sessions.map(session => ({ type: 'session', session }))
      : [{ type: 'notice', label: this.loading ? 'Discovering local sessions…' : 'No local session records found' }];
    if (node.type === 'harnesses') {
      const providers = new Set([...this.harnesses.map(harness => harness.provider), ...this.catalog.sessions.map(session => session.provider)]);
      return providers.size ? [...providers].sort((a,b)=>labels[a].localeCompare(labels[b])).map(provider => ({type:'provider',provider}))
        : [{ type: 'notice', label: 'No known local harness stores found' }];
    }
    if (node.type === 'provider') {
      const matches = this.catalog.sessions.filter(session => session.provider === node.provider);
      if (matches.length) return matches.map(session => ({ type: 'session', session }));
      return [{ type: 'notice', label: this.harnesses.find(harness => harness.provider === node.provider)?.detail || 'No records found' }];
    }
    return [];
  }

  getTreeItem(node: Node): vscode.TreeItem {
    if (node.type === 'all') {
      const item = new vscode.TreeItem('All sessions', vscode.TreeItemCollapsibleState.Expanded);
      item.description = this.loading ? 'Scanning…' : String(this.catalog.sessions.length);
      item.iconPath = new vscode.ThemeIcon('history');
      return item;
    }
    if (node.type === 'harnesses') {
      const item = new vscode.TreeItem('Agent harnesses', vscode.TreeItemCollapsibleState.Collapsed);
      item.description = String(this.harnesses.length) + ' detected';
      item.iconPath = new vscode.ThemeIcon('extensions');
      return item;
    }
    if (node.type === 'provider') {
      const harness = this.harnesses.find(item => item.provider === node.provider);
      const item = new vscode.TreeItem(labels[node.provider], vscode.TreeItemCollapsibleState.Collapsed);
      item.description = String(this.catalog.sessions.filter(session => session.provider === node.provider).length) + ' sessions';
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
    // The same session may appear in All sessions and a harness group. VS Code
    // requires unique tree identities across appearances, so let it assign IDs.
    const created = session.created_ms != null ? new Date(session.created_ms).toLocaleString() : 'Creation unknown';
    item.description = labels[session.provider] + ' · ' + created + (session.workspace ? ' · ' + path.basename(session.workspace) : '');
    item.tooltip = [session.path, 'Created: ' + created + ' (' + session.created_source + ')', session.coverage, session.workspace || 'Workspace unavailable'].join('\n');
    item.iconPath = new vscode.ThemeIcon(session.parent_id ? 'git-branch' : 'comment-discussion');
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
  let selectedPayload: any;
  let generation = 0;
  let ready = false;
  const allowedDocuments = new Set<string>();
  const workspacePaths = () => (vscode.workspace.workspaceFolders || []).filter(folder => folder.uri.scheme === 'file').map(folder => folder.uri.fsPath);
  const encoding = () => {
    const value = vscode.workspace.getConfiguration('contextUnfold').get<string>('encoding', 'auto');
    return value === 'auto' ? null : value;
  };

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
    created.onDidDispose(() => { if (panel === created) { panel = undefined; ready = false; selected = undefined; generation++; allowedDocuments.clear(); } });
    created.webview.onDidReceiveMessage(async (message: any) => {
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
          filter: message.filter ?? '', offset: message.offset ?? 0, card: message.card, child: message.child, encoding: encoding(),
        });
        if (current !== generation) throw new Error('Selection changed');
        if (operation === 'child' && data?.session?.path) allowedDocuments.add(data.session.path);
        await created.webview.postMessage({ type: 'response', id: message.id, data });
      } catch (error) {
        await created.webview.postMessage({ type: 'response', id: message.id, error: String(error) });
      }
    });
    const nonce = randomBytes(24).toString('base64');
    const csp = "default-src 'none'; script-src 'nonce-" + nonce + "'; style-src " + created.webview.cspSource + "; img-src " + created.webview.cspSource + "; connect-src 'none'";
    created.webview.html = html.replace('<head>', '<head><meta http-equiv="Content-Security-Policy" content="' + csp + '">')
      .replace(/(src|href)="\.\/([^"]+)"/g, (_, attr: string, relative: string) =>
        attr + '="' + created.webview.asWebviewUri(vscode.Uri.joinPath(root, ...relative.split('/'))) + '"')
      .replace('<script ', '<script nonce="' + nonce + '" ');
    return created;
  }

  async function open(session: Session) {
    if (!tree.catalog.sessions.some(item => item.path === session.path)) throw new Error('Session was not discovered');
    const current = ++generation;
    selected = session;
    selectedPayload = undefined;
    allowedDocuments.clear();
    const editor = await createPanel();
    editor.title = 'Context Unfold: ' + session.title;
    editor.webview.postMessage({ type: 'loading' });
    const folders = workspacePaths();
    const workspace = session.id === "synthetic-demo" ? vscode.Uri.joinPath(context.extensionUri, "demo", "workspace").fsPath : folders.find(folder => session.workspace && (session.workspace === folder || session.workspace.startsWith(folder + path.sep))) || null;
    try {
      const data = await worker.request({ operation: 'open', path: session.path, workspace,
        codex_home: session.id === "synthetic-demo" ? null : vscode.workspace.getConfiguration('contextUnfold').get<string>('codexHome', '') || null, encoding: encoding() });
      if (current !== generation) return;
      allowedDocuments.add(session.path);
      selectedPayload = { type: 'session', data };
    } catch (error) {
      if (current !== generation) return;
      selectedPayload = { type: 'error', error: String(error) };
    }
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
    selected = undefined; selectedPayload = undefined; allowedDocuments.clear();
    const current = ++generation;
    const editor = await createPanel();
    editor.title = 'Context Unfold: Current baseline';
    editor.webview.postMessage({ type: 'loading' });
    const data = await worker.request({ operation: 'baseline', workspace,
      codex_home: vscode.workspace.getConfiguration('contextUnfold').get<string>('codexHome', '') || null, encoding: encoding() });
    if (current !== generation) return;
    allowedDocuments.add(workspace);
    selectedPayload = { type: 'session', data };
    if (ready) editor.webview.postMessage(selectedPayload);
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
