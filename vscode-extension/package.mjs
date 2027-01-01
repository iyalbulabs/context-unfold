import { cp, mkdir, rm, copyFile, chmod, readFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';

const root = fileURLToPath(new URL('../', import.meta.url));
const stage = join(root, 'target', 'vscode-package-v5');
const { version } = JSON.parse(await readFile(join(root, 'vscode-extension', 'package.json'), 'utf8'));
const platform = { linux: 'linux', darwin: 'darwin', win32: 'win32' }[process.platform];
const architecture = { x64: 'x64', arm64: 'arm64' }[process.arch];
if (!platform || !architecture) throw new Error('Unsupported local extension target.');
const target = platform + '-' + architecture;
const executable = process.platform === 'win32' ? 'context-unfold.exe' : 'context-unfold';
await rm(stage, { recursive: true, force: true });
await mkdir(join(stage, 'bin'), { recursive: true });
for (const name of ['package.json', 'README.md']) {
    await copyFile(join(root, 'vscode-extension', name), join(stage, name));
}
await copyFile(join(root, 'LICENSE'), join(stage, 'LICENSE'));
await cp(join(root, 'vscode-extension', 'dist'), join(stage, 'dist'), { recursive: true });
await cp(join(root, 'vscode-extension', 'media'), join(stage, 'media'), { recursive: true });
await mkdir(join(stage, 'demo'));
await cp(join(root, 'tests', 'fixtures', 'workspace'), join(stage, 'demo', 'workspace'), { recursive: true });
for (const name of ['demo-session.jsonl', 'demo-child.jsonl', 'copilot-otlp.json']) {
    await copyFile(join(root, 'tests', 'fixtures', name), join(stage, 'demo', name));
}
await copyFile(join(root, 'target', 'release', executable), join(stage, 'bin', executable));
if (process.platform !== 'win32') await chmod(join(stage, 'bin', executable), 0o755);
const output = join(root, 'target', 'context-unfold-' + target + '-v' + version + '.vsix');
const npm = process.platform === 'win32' ? 'npm.cmd' : 'npm';
const result = spawnSync(npm, ['exec', '--yes', '--package=@vscode/vsce@4.1.1', '--',
    'vsce', 'package', '--target', target, '--no-dependencies', '--out', output], { cwd: stage, stdio: 'inherit' });
if (result.status !== 0) process.exit(result.status || 1);
console.log(output);
