import { realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const root = fileURLToPath(new URL('.', import.meta.url));
const project = realpathSync.native(fileURLToPath(new URL('..', import.meta.url)));

export default defineConfig({
  root,
  plugins: [react(), {
    name: 'math-bank-development-identity',
    configureServer(server) {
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
    headers: { 'Cache-Control': 'no-store' },
  },
});
