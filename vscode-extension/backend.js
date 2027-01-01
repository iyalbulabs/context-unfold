'use strict';

const { spawn } = require('node:child_process');

const apiRoute = /^\/api\/(?:catalog|workspace\/\d+(?:\/preview\/\d+)?|session\/\d+(?:\/preview\/\d+)?)$/;

function startBackend(binary, args) {
    const child = spawn(binary, ['serve', ...args], {
        stdio: ['ignore', 'pipe', 'pipe'],
        windowsHide: true,
    });
    let output = '';
    let stderr = '';
    child.stderr.on('data', chunk => {
        // Error output can include source paths. Keep it local and bounded.
        stderr = (stderr + chunk.toString()).slice(-2048);
    });
    const address = new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
            child.kill();
            reject(new Error('Context Unfold backend did not start in time.'));
        }, 15000);
        child.once('error', error => {
            clearTimeout(timer);
            reject(error);
        });
        child.once('exit', code => {
            clearTimeout(timer);
            reject(new Error('Backend stopped (' + code + '). ' + stderr.trim()));
        });
        child.stdout.on('data', chunk => {
            output = (output + chunk.toString()).slice(-2048);
            const match = output.match(/Context Unfold: (http:\/\/127\.0\.0\.1:\d+)\//);
            if (match) {
                clearTimeout(timer);
                resolve(match[1]);
            }
        });
    });
    return {
        address,
        stop: () => child.kill(),
        async request(path) {
            if (typeof path !== 'string' || !apiRoute.test(path)) {
                throw new Error('Unsupported evidence route.');
            }
            const url = await address;
            const response = await fetch(url + path, {
                headers: { 'x-context-unfold': 'local-ui' },
                redirect: 'error',
                signal: AbortSignal.timeout(30000),
            });
            if (!response.ok) {
                throw new Error('Could not load local evidence (' + response.status + ').');
            }
            return response.json();
        },
    };
}

module.exports = { startBackend };
