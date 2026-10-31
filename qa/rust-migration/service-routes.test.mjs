import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';

const frontendRequire = createRequire(new URL('../../frontend/package.json', import.meta.url));
const typescript = frontendRequire('typescript');
const source = await readFile(new URL('../../frontend/src/service.ts', import.meta.url), 'utf8');
const transpiled = typescript.transpileModule(source, {
  compilerOptions: {
    module: typescript.ModuleKind.CommonJS,
    target: typescript.ScriptTarget.ES2022,
  },
  fileName: 'service.ts',
  reportDiagnostics: true,
});
assert.deepEqual(transpiled.diagnostics, []);
const loaded = { exports: {} };
new Function('exports', 'require', 'module', transpiled.outputText)(loaded.exports, frontendRequire, loaded);
const { api, downloadOriginal, contentTemplateExport, contentPreviewOpen, backupCreate, backupRestorePreviewOpen, exportFile } = loaded.exports;
const previousWindow = globalThis.window;
const previousMarker = globalThis.isTauri;
const previousFetch = globalThis.fetch;
let invoked = [];
let fetched = [];
let tested = 0;
const result = { workspace_session:'test-session', marker: 'native response' };
const json = (method, body) => ({ method, body: JSON.stringify(body) });

globalThis.isTauri = true;
globalThis.window = {
  __TAURI_INTERNALS__: {
    invoke: (command, args) => {
      if(command==='workspace_session')return Promise.resolve('test-session');
      const {workspaceSession,...businessArgs}=args??{};
      if(workspaceSession!==undefined)assert.equal(workspaceSession,'test-session');
      invoked.push({ command, args:businessArgs });
      return Promise.resolve(result);
    },
  },
};
globalThis.fetch = () => assert.fail('Desktop requests must not reach HTTP');

async function test(name, operation) {
  invoked = [];
  await operation();
  tested += 1;
  console.log(`PASS ${name}`);
}

async function route(path, init, command, args) {
  invoked = [];
  assert.strictEqual(await api(path, init), result);
  assert.deepEqual(invoked, [{ command, args: args ?? {} }]);
}

try {
  await test('basket CRUD uses explicit commands and snapshots are unavailable', async () => {
    const patch = {
      name: '中文题篮',
      question_ids: [7, 2],
      settings: { default_score: 5, answer_space: 0, space_mode: 'manual' },
      items: [{ question_id: 7, score: 2.5, answer_space: 2 }],
    };
    await route('/baskets', undefined, 'baskets_list', undefined);
    await route('/baskets', json('POST', patch), 'baskets_create', { patch });
    await route('/baskets/13', undefined, 'baskets_get', { id: 13 });
    await route('/baskets/13', json('patch', patch), 'baskets_update', { id: 13, patch });
    await route('/baskets/13', { method: 'DELETE' }, 'baskets_delete', { id: 13 });
    await assert.rejects(api('/baskets/13/snapshot', {method:'POST'}), /尚未通过桌面迁移验收/);
    await assert.rejects(api('/snapshots/17'), /尚未通过桌面迁移验收/);
  });

  await test('mistake CRUD, Unicode filters, and reviews retain complete request fields', async () => {
    const patch = { question_id: 7, cause: '运算', notes: '√2', status: '待复习' };
    await route('/mistakes', undefined, 'mistakes_list', { status: '' });
    await route('/mistakes?status=' + encodeURIComponent('已掌握'), undefined, 'mistakes_list', { status: '已掌握' });
    await route('/mistakes', json('POST', patch), 'mistakes_create', { patch });
    await route('/mistakes/5', undefined, 'mistakes_get', { id: 5 });
    await route('/mistakes/5', json('PATCH', { notes: '' }), 'mistakes_update', { id: 5, patch: { notes: '' } });
    const review = { note: '复习一次', status: '已掌握' };
    await route('/mistakes/5/reviews', json('POST', review), 'mistake_review', { id: 5, patch: review });
    await route('/mistakes/5', { method: 'delete' }, 'mistakes_delete', { id: 5 });
  });

  await test('question edits separate revision without dropping unsupported fields', async () => {
    const changes = { title: '标题', notes: '', stem_html: '<p>不能假成功</p>', unknown_field: { nested: null } };
    await route('/questions/7', json('PATCH', { expected_revision: 4, ...changes }), 'question_update', { id: 7, expectedRevision: 4, changes });
    await route('/questions/7', { method: 'DELETE' }, 'question_delete', { id: 7 });
  });

  await test('recommendations preserve the default and integer limit for Rust normalization', async () => {
    await route('/recommendations?question_id=7', undefined, 'recommendations_list', { questionId: 7, limit: 12 });
    await route('/recommendations?question_id=7&limit=-2', undefined, 'recommendations_list', { questionId: 7, limit: -2 });
    await route('/recommendations?question_id=7&limit=50', undefined, 'recommendations_list', { questionId: 7, limit: 50 });
  });

  await test('catalog and native course import use explicit commands without caller supplied files', async () => {
    await route('/catalog', undefined, 'catalog_get', undefined);
    await route('/packages/preview', { method: 'POST' }, 'package_preview', undefined);
    await route('/packages/apply', json('POST', { preview_id: 'preview-token', use_incoming: ['course:q2'] }), 'package_apply', { previewId: 'preview-token', useIncoming: ['course:q2'] });
    await route('/packages/cancel', json('POST', { preview_id: 'preview-token' }), 'package_cancel', { previewId: 'preview-token' });
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = () => Promise.resolve(null);
    assert.strictEqual(await api('/packages/preview', { method: 'POST' }), null, 'Closing the native picker is a benign cancellation');
    window.__TAURI_INTERNALS__.invoke = invoke;
  });

  await test('course requests reject paths, bytes, missing tokens and malformed adoption choices before IPC', async () => {
    for (const [path, init] of [
      ['/packages/preview', json('POST', { path: 'C:/private/package.zip' })],
      ['/packages/preview', { method: 'POST', body: new FormData() }],
      ['/packages/apply', json('POST', { use_incoming: [] })],
      ['/packages/apply', json('POST', { preview_id: 'preview-token', use_incoming: [2] })],
      ['/packages/cancel', json('POST', { preview_id: '' })],
    ]) await assert.rejects(api(path, init), error => error.code === 'invalid_input');
    assert.deepEqual(invoked, []);
  });

  await test('removed original download helper stays removed; question source pages remain available', async () => {
    assert.equal(downloadOriginal, undefined, 'The catalog download area was removed; do not restore a phantom UI contract');
    const invoke=window.__TAURI_INTERNALS__.invoke;
    const source={id:7,source_pages:[{id:'original-page',html:'<p>原稿页面</p><img src="/assets/'+ 'a'.repeat(64)+'.svg">'}]};
    window.__TAURI_INTERNALS__.invoke=(command,args)=>{assert.equal(command,'question_get');assert.equal(args.id,7);return Promise.resolve(source);};
    assert.strictEqual(await api('/questions/7'),source);
    assert.deepEqual(source.source_pages,[{id:'original-page',html:'<p>原稿页面</p><img src="/assets/'+ 'a'.repeat(64)+'.svg">'}]);
    window.__TAURI_INTERNALS__.invoke=invoke;
  });

  await test('content files and backups use native dialogs and explicit confirmation commands', async () => {
    for (const helper of [contentTemplateExport, contentPreviewOpen, backupCreate, backupRestorePreviewOpen]) {
      assert.equal(typeof helper, 'function', 'Desktop file operations need explicit native entry points');
    }
    await contentTemplateExport([7, 2]);
    await contentTemplateExport([]);
    await contentPreviewOpen();
    await backupCreate();
    await backupRestorePreviewOpen();
    assert.deepEqual(invoked, [
      { command: 'content_template_export', args: { questionIds: [7, 2] } },
      { command: 'content_template_export', args: { questionIds: [] } },
      { command: 'content_preview', args: {} },
      { command: 'backup_create', args: {} },
      { command: 'backup_restore_preview', args: {} },
    ]);
    const patch = { preview_id: 'content-token', reviewed_ids: [7, 2], answer_reviewed_ids: [7] };
    await route('/content/apply', json('POST', patch), 'content_apply', { patch });
    await route('/content/cancel', json('POST', { preview_id: 'content-token' }), 'content_cancel', { previewId: 'content-token' });
    await route('/restore/apply', json('POST', { preview_id: 'restore-token' }), 'backup_restore_apply', { previewId: 'restore-token' });
    await route('/restore/cancel', json('POST', { preview_id: 'restore-token' }), 'backup_restore_cancel', { previewId: 'restore-token' });
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = () => Promise.resolve(null);
    for (const helper of [() => contentTemplateExport([]), contentPreviewOpen, backupCreate, backupRestorePreviewOpen]) assert.strictEqual(await helper(), null);
    window.__TAURI_INTERNALS__.invoke = invoke;
  });

  await test('native file APIs reject caller paths and malformed template IDs without HTTP fallback', async () => {
    for (const ids of [[0], [1.5], ['7'], [9007199254740992]]) await assert.rejects(contentTemplateExport(ids), error => error.code === 'invalid_input');
    for (const path of ['/content/preview', '/restore/preview']) {
      await assert.rejects(api(path, json('POST', { path: 'C:/private/input' })), error => error.code === 'invalid_input');
      await assert.rejects(api(path, { method: 'POST', body: new FormData() }), error => error.code === 'invalid_input');
    }
    await assert.rejects(api('/restore', { method: 'POST', body: new FormData() }), /尚未通过桌面迁移验收/);
    assert.deepEqual(invoked, []);
  });

  await test('content validation details include each question and field in the visible message', async () => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const details = { errors: [{ index: 0, id: 7, field: 'notes', message: '备注必须是文本' }, { index: 1, id: 2, field: 'answer_html', message: '答案含无效图片' }] };
    window.__TAURI_INTERNALS__.invoke = () => Promise.reject({ code: 'content_validation', message: '填写文件未通过校验', details });
    await assert.rejects(contentPreviewOpen(), error => error.code === 'content_validation' && error.details === details && error.message.includes('题 7 · notes：备注必须是文本') && error.message.includes('题 2 · answer_html：答案含无效图片'));
    window.__TAURI_INTERNALS__.invoke = invoke;
  });

  await test('invalid JSON, revisions, and identifiers fail before invoking native code', async () => {
    const invalidRequests = [
      ['/baskets', { method: 'POST' }],
      ['/baskets', { method: 'POST', body: '{' }],
      ['/baskets', json('POST', [])],
      ['/mistakes', json('POST', null)],
      ['/mistakes/0', { method: 'DELETE' }],
      ['/questions/7', json('PATCH', { title: '缺版本' })],
      ...[0, -1, 1.5, '1', true, null, 9007199254740992].map(expected_revision => ['/questions/7', json('PATCH', { expected_revision })]),
      ['/recommendations', undefined],
      ['/recommendations?question_id=NaN', undefined],
      ['/recommendations?question_id=7&limit=1.5', undefined],
      ['/recommendations?question_id=7&limit=', undefined],
      ['https://other.invalid/baskets', undefined],
      ['//other.invalid/mistakes', undefined],
    ];
    for (const [path, init] of invalidRequests) {
      await assert.rejects(api(path, init), error => error instanceof Error && error.code === 'invalid_input');
    }
    assert.deepEqual(invoked, []);
  });

  await test('unsupported legacy export routes and method combinations remain unavailable', async () => {
    for (const [path, init] of [
      ['/baskets/7/export', json('POST', { format: 'pdf' })],
      ['/baskets/7', json('POST', {})],
      ['/mistakes/7/reviews', undefined],
      ['/snapshots/7', { method: 'DELETE' }],
      ['/api/baskets', undefined],
    ]) {
      await assert.rejects(api(path, init), /尚未通过桌面迁移验收/);
    }
    assert.deepEqual(invoked, []);
  });

  await test('structured native errors retain code, message, and details', async () => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const details = { expected: 4, actual: 5 };
    window.__TAURI_INTERNALS__.invoke = () => Promise.reject({ code: 'version_conflict', message: '题目已被更新', details });
    await assert.rejects(api('/questions/7', json('PATCH', { expected_revision: 4, notes: '笔记' })), error => error.message === '题目已被更新' && error.code === 'version_conflict' && error.details === details);
    window.__TAURI_INTERNALS__.invoke = invoke;
  });

  await test('pre-cancelled mutation never reaches IPC', async () => {
    const controller = new AbortController();
    controller.abort();
    await assert.rejects(api('/baskets', { ...json('POST', { name: '取消' }), signal: controller.signal }), error => error.name === 'AbortError');
    assert.deepEqual(invoked, []);
  });

  await test('catalog and current basket use the same native export command', async () => {
    for (const source of [{kind:'catalog',question_ids:[3,1]},{kind:'basket',basket_id:2}]) {
      invoked=[];const request={source,format:'docx',teacher:false};assert.strictEqual(await exportFile(request),result);assert.deepEqual(invoked,[{command:'export_start',args:{request}}]);
    }
    assert.throws(()=>exportFile({source:{kind:'catalog',question_ids:[0]},format:'pdf'}));
    assert.throws(()=>exportFile({source:{kind:'snapshot',basket_id:2,snapshot_id:7},format:'docx'}),/快照功能已移除/);
  });
  await test('manual creation uses the same edit payload through an explicit native command',async()=>{
    await route('/questions',json('POST',{title:'合成创建',stem_html:'<p>题目.</p>'}),'question_create',{changes:{title:'合成创建',stem_html:'<p>题目.</p>'}});
  });

  await test('legacy HTTP keeps its original path, JSON body, and cancellation signal', async () => {
    globalThis.isTauri = false;
    globalThis.window = {};
    globalThis.fetch = (path, init) => {
      fetched.push({ path, init });
      return Promise.resolve({ ok: true, status: 200, json: () => Promise.resolve(result) });
    };
    const controller = new AbortController();
    const init = { ...json('PATCH', { expected_revision: 4, notes: '旧版' }), signal: controller.signal };
    assert.strictEqual(await api('/questions/7', init), result);
    assert.equal(fetched.length, 1);
    assert.equal(fetched[0].path, '/api/questions/7');
    assert.equal(fetched[0].init.method, 'PATCH');
    assert.equal(fetched[0].init.body, init.body);
    assert.equal(fetched[0].init.signal, controller.signal);
    assert.deepEqual(fetched[0].init.headers, { 'Content-Type': 'application/json' });
    assert.deepEqual(invoked, []);
    const form = new FormData();
    form.append('file', new Blob(['package']), 'course.zip');
    await api('/packages/preview', { method: 'POST', body: form });
    assert.equal(fetched[1].path, '/api/packages/preview');
    assert.strictEqual(fetched[1].init.body, form);
    assert.strictEqual(fetched[1].init.headers, undefined);
  });

  console.log(`${tested} service route checks passed; native business behavior is tested separately.`);
} finally {
  globalThis.window = previousWindow;
  globalThis.isTauri = previousMarker;
  globalThis.fetch = previousFetch;
}
