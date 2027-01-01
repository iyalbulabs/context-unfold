'use strict';

const vscode = require('vscode');
const fs = require('node:fs/promises');
const path = require('node:path');
const { randomBytes } = require('node:crypto');
const { startBackend } = require('./backend');

const panels = new Set();

async function openPanel(context, workspaces, sessions, codexHome) {
    const extension = context.extensionUri;
    const webRoot = vscode.Uri.joinPath(extension, 'web');
    const binary = vscode.Uri.joinPath(extension, 'bin',
        process.platform === 'win32' ? 'context-unfold.exe' : 'context-unfold').fsPath;
    const args = [workspaces[0]];
    for (const workspace of workspaces.slice(1)) {
        args.push('--workspace', workspace);
    }
    if (codexHome) args.push('--codex-home', codexHome);
    args.push(...sessions);

    // Start the backend before showing the panel so startup failures are visible.
    const backend = startBackend(binary, args);
    try {
        await backend.address;
        const html = await fs.readFile(vscode.Uri.joinPath(webRoot, 'index.html').fsPath, 'utf8');
        const panel = vscode.window.createWebviewPanel('contextUnfold', 'Context Unfold',
            vscode.ViewColumn.Active, {
                enableScripts: true,
                retainContextWhenHidden: true,
                localResourceRoots: [webRoot],
            });
        panels.add(panel);
        panel.onDidDispose(() => {
            backend.stop();
            panels.delete(panel);
        });
        panel.webview.onDidReceiveMessage(async message => {
            if (message?.type !== 'contextUnfoldRequest' || !Number.isSafeInteger(message.id)) return;
            try {
                const data = await backend.request(message.path);
                await panel.webview.postMessage({ type: 'contextUnfoldResponse', id: message.id, data });
            } catch (error) {
                await panel.webview.postMessage({ type: 'contextUnfoldResponse', id: message.id, error: error.message });
            }
        });
        const nonce = randomBytes(24).toString('base64');
        const csp = [
            "default-src 'none'",
            "script-src 'nonce-" + nonce + "'",
            "style-src " + panel.webview.cspSource + " 'unsafe-inline'",
            "connect-src 'none'",
            "img-src " + panel.webview.cspSource,
        ].join('; ');
        const script = panel.webview.asWebviewUri(vscode.Uri.joinPath(webRoot, 'app.js'));
        const style = panel.webview.asWebviewUri(vscode.Uri.joinPath(webRoot, 'style.css'));
        panel.webview.html = html
            .replace('<head>', '<head>\n<meta http-equiv="Content-Security-Policy" content="' + csp + '">')
            .replace('href="/style.css"', 'href="' + style + '"')
            .replace('type="module"', 'defer')
            .replace('src="/app.js"', 'nonce="' + nonce + '" src="' + script + '"');
    } catch (error) {
        backend.stop();
        throw error;
    }
}

async function workspacePaths() {
    const folders = (vscode.workspace.workspaceFolders || []).filter(folder => folder.uri.scheme === 'file');
    if (folders.length) return folders.map(folder => folder.uri.fsPath);
    const picked = await vscode.window.showOpenDialog({
        canSelectFiles: false,
        canSelectFolders: true,
        canSelectMany: true,
        openLabel: 'Inspect workspace',
    });
    return (picked || []).map(uri => uri.fsPath);
}

function activate(context) {
    const command = (id, handler) => context.subscriptions.push(vscode.commands.registerCommand(id, async (...args) => {
        try {
            if (!vscode.workspace.isTrusted) {
                throw new Error('Open a trusted workspace to inspect local context.');
            }
            await handler(...args);
        } catch (error) {
            vscode.window.showErrorMessage('Context Unfold: ' + error.message);
        }
    }));
    const configuredHome = () => vscode.workspace.getConfiguration('contextUnfold').get('codexHome', '');
    command('contextUnfold.open', async () => {
        const workspaces = await workspacePaths();
        if (workspaces.length) await openPanel(context, workspaces, [], configuredHome());
    });
    command('contextUnfold.openSession', async resource => {
        const workspaces = await workspacePaths();
        if (!workspaces.length) return;
        const files = resource?.scheme === 'file' && path.extname(resource.fsPath) === '.jsonl'
            ? [resource]
            : await vscode.window.showOpenDialog({
                canSelectFiles: true, canSelectFolders: false, canSelectMany: true,
                filters: { 'Codex session': ['jsonl'] },
                openLabel: 'Inspect session',
            });
        if (files?.length) await openPanel(context, workspaces, files.map(file => file.fsPath), configuredHome());
    });
    command('contextUnfold.demo', async () => {
        const root = vscode.Uri.joinPath(context.extensionUri, 'demo');
        await openPanel(context, [vscode.Uri.joinPath(root, 'workspace').fsPath],
            [vscode.Uri.joinPath(root, 'demo-session.jsonl').fsPath], '');
    });
}

function deactivate() {
    for (const panel of panels) panel.dispose();
}

module.exports = { activate, deactivate };
