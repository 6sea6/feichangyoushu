import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const frontendRequire = createRequire(new URL('../../frontend/package.json', import.meta.url));
const { build } = frontendRequire('esbuild');
const { chromium } = createRequire('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/package.json')('playwright');
const bundle = await build({
  stdin: { contents: "import React from 'react';import{createRoot}from'react-dom/client';import App from './src/App';createRoot(document.getElementById('root')).render(React.createElement(App));", resolveDir: fileURLToPath(new URL('../../frontend/', import.meta.url)) },
  bundle: true, write: false, format: 'iife', jsx: 'automatic', define: { 'process.env.NODE_ENV': '"production"' },
});
const css = await readFile(new URL('../../frontend/src/styles.css', import.meta.url), 'utf8');
const browser = await chromium.launch({ channel: 'msedge', headless: true });
const digest = 'a'.repeat(64), first = 'b'.repeat(32), second = 'c'.repeat(32), late = 'd'.repeat(32);
const question = { id: 1, title: '合成题', stem_html: `<p>合成题图</p><img src="/assets/${digest}.svg">`, group: '', chapter: '', lesson: '', knowledge: [], methods: [], difficulty: 3 };
const preview = token => ({ preview_id: token, package: { id: 'synthetic', title: '合成课程', revision: 1 }, counts: { new: 0, updated: 0, unchanged: 0, conflicts: 1 }, changes: [{ key: 'q1', title: '合成题', kind: 'conflict', fields: [], local: question, incoming: question }] });
async function open(desktop) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
  await page.route('http://math-assets.localhost/**', route => route.fulfill({ contentType: 'image/svg+xml', body: '<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="40" height="40" fill="green"/></svg>' }));
  await page.goto('about:blank');
  await page.evaluate(({ desktop, question }) => {
    globalThis.isTauri = desktop;
    globalThis.calls = [];
    globalThis.nextPreview = null;
    const catalog = { sources: [{ id: 'course:synthetic', title: '合成课程', kind: 'course', question_ids: [1], children: [], originals: [{ id: 'original', title: '合成原稿', download_url: '/api/originals/synthetic/original', size: 4, sha256: '' }] }], uncatalogued_count: 0 };
    const result = command => command === 'metadata_get' ? { workspace_warnings: [{ code: 'course_recovery_incomplete', message: '合成恢复警告：请检查上次课程导入' }] } : command === 'questions_list' ? { items: [question], total: 1, page: 1, page_size: 16 } : command === 'question_get' ? question : command === 'catalog_get' ? catalog : null;
    window.__TAURI_INTERNALS__ = { invoke: async (command, args) => {
      calls.push({ command, args });
      if (command === 'package_preview') return typeof nextPreview === 'string' ? new Promise(resolve => { globalThis.finishPreview = resolve; }) : nextPreview;
      if (command === 'package_apply') return { new: 0, updated: 1, kept_local: 0 };
      return result(command);
    } };
    globalThis.fetch = async (path, init) => {
      calls.push({ path, hasFile: init?.body instanceof FormData && init.body.has('file') });
      return { ok: true, status: 200, json: async () => path === '/api/meta' ? {} : path.startsWith('/api/questions') ? result('questions_list') : nextPreview };
    };
    Object.defineProperty(globalThis, 'localStorage', { value: { getItem: () => null, setItem: () => {} }, configurable: true });
  }, { desktop, question });
  await page.setContent(`<style>${css}</style><div id="root"></div>`);
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  await page.getByRole('button', { name: '资料导入', exact: true }).click();
  return page;
}
try {
  const page = await open(true);
  assert.equal(await page.getByText('合成恢复警告：请检查上次课程导入', { exact: true }).count(), 1, 'Workspace recovery warnings must remain visible');
  assert.equal(await page.locator('.package-upload input[type=file]').count(), 0, 'Desktop imports must open the native file picker');
  const choose = page.getByRole('button', { name: '选择数据包并预览', exact: true });
  await choose.click();
  await choose.waitFor({ state: 'visible' });
  assert.equal(await page.locator('.package-error').count(), 0, 'Closing the file picker must be benign');
  await page.evaluate(value => { nextPreview = value; }, preview(first));
  await choose.click();
  await page.getByRole('heading', { name: '合成课程', exact: true }).waitFor();
  await page.getByText('对照本地与新版题目', { exact: true }).click();
  const local = page.frameLocator('iframe[title="合成题本地版本"]').locator('img');
  const incoming = page.frameLocator('iframe[title="合成题新版题目"]').locator('img');
  assert.equal(await local.getAttribute('src'), `http://math-assets.localhost/workspace/${digest}.svg`);
  assert.equal(await incoming.getAttribute('src'), `http://math-assets.localhost/preview/${first}/${digest}.svg`);
  await incoming.evaluate(image => image.decode());
  await local.evaluate(image => image.decode());
  assert.equal(await page.evaluate(() => nextPreview.changes[0].incoming.stem_html), question.stem_html, 'Displaying native assets must leave the incoming record editable with logical URLs');
  await page.screenshot({ path: fileURLToPath(new URL('course-frontend-native.png', import.meta.url)), fullPage: true });
  await page.evaluate(value => { nextPreview = value; }, preview(second));
  await choose.click();
  await page.waitForFunction(token => calls.some(call => call.command === 'package_cancel' && call.args.previewId === token), first);
  await page.getByRole('button', { name: '我的题库', exact: true }).click();
  await page.waitForFunction(token => calls.some(call => call.command === 'package_cancel' && call.args.previewId === token), second);
  await page.getByRole('button', { name: '原资料目录', exact: true }).click();
  await page.getByRole('button', { name: '合成课程', exact: true }).click();
  await page.locator('.catalog-question-list .question-card').waitFor();
  assert.equal(await page.getByRole('link', { name: /下载完整原稿PDF/ }).count(), 0, 'Catalog must not expose the removed original-download area');
  assert.equal(await page.locator('.catalog-source-tabs').count(), 0, 'Catalog must not expose the removed source controls');
  assert.equal(await page.evaluate(() => calls.filter(call => call.command === 'original_download').length), 0);
  await page.getByRole('button', { name: '资料导入', exact: true }).click();
  await page.evaluate(() => { nextPreview = 'pending'; });
  await choose.click();
  await page.waitForFunction(() => typeof finishPreview === 'function');
  await page.getByRole('button', { name: '我的题库', exact: true }).click();
  await page.evaluate(value => finishPreview(value), preview(late));
  await page.waitForFunction(token => calls.some(call => call.command === 'package_cancel' && call.args.previewId === token), late);
  await page.getByRole('button', { name: '资料导入', exact: true }).click();
  await page.evaluate(value => { nextPreview = value; }, preview(first));
  await choose.click();
  await page.getByLabel('合成题冲突处理', { exact: true }).selectOption('incoming');
  await page.getByRole('button', { name: '确认导入', exact: true }).click();
  await page.locator('.package-result').waitFor();
  assert.deepEqual(await page.evaluate(() => calls.find(call => call.command === 'package_apply').args), { previewId: first, useIncoming: ['q1'] });
  const legacy = await open(false);
  await legacy.locator('.package-upload input[type=file]').setInputFiles({ name: 'synthetic.zip', mimeType: 'application/zip', buffer: Buffer.from('synthetic') });
  await legacy.evaluate(value => { nextPreview = value; }, preview(first));
  await legacy.getByRole('button', { name: '上传并预览', exact: true }).click();
  await legacy.getByRole('heading', { name: '合成课程', exact: true }).waitFor();
  assert.ok(await legacy.evaluate(() => calls.some(call => call.path === '/api/packages/preview' && call.hasFile)));
  await legacy.screenshot({ path: fileURLToPath(new URL('course-frontend-browser.png', import.meta.url)), fullPage: true });
  console.log('PASS native picker cancellation, isolated image previews, token cleanup, catalog controls removed and legacy multipart input');
} finally {
  await browser.close();
}
