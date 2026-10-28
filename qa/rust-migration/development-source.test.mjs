import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { mkdir, open, unlink, writeFile } from 'node:fs/promises';
import { realpathSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';

const project = fileURLToPath(new URL('../../', import.meta.url));
const frontendRequire = createRequire(new URL('../../frontend/package.json', import.meta.url));
const { createServer } = await import(pathToFileURL(frontendRequire.resolve('vite')).href);
const { chromium } = createRequire('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/package.json')('playwright');
const server = await createServer({ configFile: fileURLToPath(new URL('../../frontend/vite.desktop.config.mjs', import.meta.url)), clearScreen: false });
const moduleName = `.development-hmr-probe-${process.pid}.js`;
const modulePath = fileURLToPath(new URL(`../../frontend/${moduleName}`, import.meta.url));
const output = new URL('../live-development-20261026/', import.meta.url);
let browser, ownsModule = false;
try {
  await server.listen();
  assert.equal(server.config.server.host, '127.0.0.1');
  assert.equal(server.config.server.strictPort, true);
  const identity = await (await fetch('http://127.0.0.1:5173/__math_bank_dev__')).json();
  assert.equal(identity.kind, 'math-bank-desktop-dev');
  assert.equal(identity.project, realpathSync.native(project));
  browser = await chromium.launch({ channel: 'msedge', headless: true });
  const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.addInitScript(() => {
    globalThis.isTauri = true;
    window.__DEVELOPMENT_COMMANDS__ = [];
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
    const question = { id: 1263, title: 'retired title must never be shown', stem_html: '<p>合成题干</p>', group: '课时练习', chapter: '第16章', lesson: '专题', knowledge: [], methods: [], difficulty: 3, revision: 1 };
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1, unregisterCallback: () => {},
      invoke: async command => {
        window.__DEVELOPMENT_COMMANDS__.push(command);
        if (command === 'questions_list') return { items: [question], total: 1, page: 1, page_size: 16 };
        if (command === 'metadata_get') return { question_types: [], groups: [], chapters: [], lessons: [], knowledge: [], methods: [], counts: { questions: 1, mistakes: 0 } };
        if (command === 'tasks_list') return [{id:1,task_id:'b'.repeat(32),kind:'export',request:{},status:'succeeded',stage:'已完成',progress:100,can_cancel:false}];
        if (command === 'plugin:event|listen') return 1;
        if (command === 'library_export') {
          if (window.__LIBRARY_EXPORT_MODE__ === 'failure') throw new Error('合成导出失败');
          return window.__LIBRARY_EXPORT_MODE__ === 'success' ? { filename: '全部题库.zip', bytes: 2048, count: 3 } : null;
        }
        return [];
      },
    };
  });
  await page.goto('http://127.0.0.1:5173/');
  await page.locator('.question-card .question-open').waitFor();
  assert.equal(await page.getByRole('button', { name: '手工创建', exact: true }).count(), 0);
  assert.equal(await page.locator('.question-card .question-title').count(), 0);
  assert.equal(await page.getByText('retired title must never be shown', {exact:true}).count(), 0);
  await page.getByLabel('选中题目1263', {exact:true}).check();
  assert.equal(await page.locator('.selection-bar').count(), 0);
  assert.ok(!(await page.locator('.page-heading').innerText()).includes('已选'));
  assert.equal(await page.locator('.desktop-task-toggle').count(),0,'Historical completed tasks must not keep the panel entry visible');
  await page.evaluate(() => window.dispatchEvent(new CustomEvent('math-export-saved', {detail:{output_id:'a'.repeat(32),filename:'数学课堂练习.docx',bytes:100,questions:1,saved_path:'synthetic.docx'}})));
  const collapse=page.getByRole('button',{name:'收起',exact:true});
  const openResult=page.getByRole('button',{name:'打开成果',exact:true});
  await openResult.waitFor();
  const top=await collapse.boundingBox(), below=await openResult.boundingBox();
  assert.ok(below.y>=top.y+top.height);
  assert.ok(Math.abs((below.x+below.width)-(top.x+top.width))<=2);
  await openResult.click();
  assert.ok((await page.evaluate(()=>window.__DEVELOPMENT_COMMANDS__)).includes('export_open'));

  const moduleBody = value => `document.documentElement.dataset.developmentHmr=${JSON.stringify(value)};import.meta.hot.accept();`;
  const moduleFile = await open(modulePath, 'wx');
  ownsModule = true;
  await moduleFile.writeFile(moduleBody('first'));
  await moduleFile.close();
  await page.evaluate(async name => { await import('/' + name); }, moduleName);
  await page.waitForFunction(() => document.documentElement.dataset.developmentHmr === 'first');
  await writeFile(modulePath, moduleBody('updated'));
  await page.waitForFunction(() => document.documentElement.dataset.developmentHmr === 'updated');
  assert.ok((await page.evaluate(() => window.__DEVELOPMENT_COMMANDS__)).includes('questions_list'));
  assert.deepEqual(errors, []);
  await mkdir(output, { recursive: true });
  await page.screenshot({ path: fileURLToPath(new URL('live-source-library.png', output)), fullPage: true });
  assert.equal(await page.getByRole('button', {name:'内容填写',exact:true}).count(),0);
  await page.getByRole('button',{name:'资料导入',exact:true}).click();
  const libraryExport=page.getByRole('button',{name:'导出全部题库',exact:true});
  await libraryExport.click(); // Cancelled native save dialog.
  await libraryExport.waitFor({state:'visible'});
  assert.equal(await page.getByText('已导出全部 3 题：全部题库.zip',{exact:true}).count(),0);
  await page.evaluate(()=>window.__LIBRARY_EXPORT_MODE__='success');
  await libraryExport.click();
  await page.getByText('已导出全部 3 题：全部题库.zip',{exact:true}).waitFor();
  await page.evaluate(()=>window.__LIBRARY_EXPORT_MODE__='failure');
  await libraryExport.click();
  await page.getByText('合成导出失败',{exact:true}).waitFor();
  assert.equal(await libraryExport.isEnabled(),true);
  assert.ok((await page.evaluate(()=>window.__DEVELOPMENT_COMMANDS__)).filter(c=>c==='library_export').length===3);
  await page.screenshot({path:fileURLToPath(new URL('live-source-library-export.png',output)),fullPage:true});
  assert.deepEqual(errors, []);
  await writeFile(new URL('live-source-result.json', output), JSON.stringify({ identity, source_loading: true, hot_update: true, manual_create_button: false, errors, scope: 'actual Vite source and hot updates; browser IPC mocked; native startup validated separately' }, null, 2));
  console.log('PASS live updates, retired UI removal, task output placement, and full-library export success/cancel/error wiring');
} finally {
  if (ownsModule) await unlink(modulePath);
  await browser?.close();
  await server.close();
}
