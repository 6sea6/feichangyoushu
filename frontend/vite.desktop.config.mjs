import { realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const root = fileURLToPath(new URL('.', import.meta.url));
const project = realpathSync.native(fileURLToPath(new URL('..', import.meta.url)));
// The browser test harness starts independent Vite instances on this same root.
// Keep their optimized React bundles out of the running desktop module graph.
const cacheDir = 'node_modules/.vite-desktop';

export default defineConfig({
  root,
  cacheDir,
  plugins: [react(), {
    name: 'math-bank-development-identity',
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const url = request.url || '';
        const immutableDep = url.startsWith(`/${cacheDir}/deps/`) && url.includes('v=');
        const cacheControl = immutableDep ? 'public, max-age=31536000, immutable' : 'no-store';
        const originalWriteHead = response.writeHead.bind(response);
        response.writeHead = (...args) => {
          if (!response.headersSent) response.setHeader('Cache-Control', cacheControl);
          return originalWriteHead(...args);
        };
        response.setHeader('Cache-Control', cacheControl);
        next();
      });
      server.middlewares.use('/__math_bank_dev__', (_request, response) => {
        response.setHeader('Content-Type', 'application/json; charset=utf-8');
        response.setHeader('Cache-Control', 'no-store');
        response.end(JSON.stringify({ kind: 'math-bank-desktop-dev', project, pid: process.pid }));
      });
    },
  }],
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
  },
});
