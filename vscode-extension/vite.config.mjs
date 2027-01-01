import { defineConfig } from 'vite';
import { resolve } from 'node:path';
export default defineConfig({
  root: resolve('editor'),
  base: './',
  esbuild: { jsx: 'automatic', jsxImportSource: 'preact' },
  build: {
    outDir: resolve('dist/editor'),
    emptyOutDir: true,
    rollupOptions: { output: { entryFileNames: 'assets/editor.js', assetFileNames: 'assets/[name][extname]' } }
  }
});
