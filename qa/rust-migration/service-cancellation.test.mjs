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
const { api } = loaded.exports;

const previousWindow = globalThis.window;
const previousMarker = globalThis.isTauri;
const previousFetch = globalThis.fetch;
const unhandled = [];
const observeUnhandled = error => unhandled.push(error);
process.on('unhandledRejection', observeUnhandled);
let invoked = [];
let fetched = 0;
let tested = 0;

globalThis.isTauri = true;
globalThis.window = { __TAURI_INTERNALS__: { invoke: undefined } };
globalThis.fetch = () => {
  fetched += 1;
  throw new Error('Desktop requests must never reach HTTP');
};

function native(operation) {
  invoked = [];
  window.__TAURI_INTERNALS__.invoke = (command, args, options) => {
    invoked.push({ command, args, options });
    return operation(command, args, options);
  };
}

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((accept, fail) => {
    resolve = accept;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function monitoredController() {
  const controller = new AbortController();
  const { signal } = controller;
  const listeners = new Set();
  const add = signal.addEventListener.bind(signal);
  const remove = signal.removeEventListener.bind(signal);
  signal.addEventListener = (event, listener, options) => {
    if (event === 'abort') listeners.add(listener);
    add(event, listener, options);
  };
  signal.removeEventListener = (event, listener, options) => {
    if (event === 'abort') listeners.delete(listener);
    remove(event, listener, options);
  };
  return { controller, signal, listeners };
}

function isAbort(error) {
  return error instanceof DOMException && error.name === 'AbortError';
}

async function test(name, operation) {
  await operation();
  assert.equal(fetched, 0, 'Desktop requests must not fall back to HTTP');
  tested += 1;
  console.log(`PASS ${name}`);
}

try {
  await test('pre-cancelled requests never invoke native commands', async () => {
    native(() => assert.fail('Native request should not start'));
    const { controller, signal, listeners } = monitoredController();
    controller.abort();
    await assert.rejects(api('/meta', { signal }), isAbort);
    assert.equal(invoked.length, 0);
    assert.equal(listeners.size, 0);
  });

  await test('in-flight cancellation rejects AbortError and ignores a later native success', async () => {
    const pending = deferred();
    native(() => pending.promise);
    const { controller, signal, listeners } = monitoredController();
    let writes = 0;
    const request = api('/questions?page=2&page_size=16&q=数学', { signal }).then(value => {
      writes += 1;
      return value;
    });
    assert.equal(invoked.length, 1);
    assert.equal(invoked[0].command, 'questions_list');
    assert.deepEqual(invoked[0].args.filter, { page: 2, page_size: 16, q: '数学' });
    assert.equal(listeners.size, 1);
    controller.abort();
    await assert.rejects(request, isAbort);
    assert.equal(listeners.size, 0);
    pending.resolve({ items: [{ id: 9 }], total: 1 });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(writes, 0);
    assert.equal(listeners.size, 0);
  });

  await test('a native failure arriving after cancellation is consumed', async () => {
    const pending = deferred();
    native(() => pending.promise);
    const { controller, signal, listeners } = monitoredController();
    const request = api('/questions/7', { signal });
    controller.abort();
    await assert.rejects(request, isAbort);
    pending.reject({ code: 'not_found', message: '过期题目不存在' });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(listeners.size, 0);
    assert.deepEqual(unhandled, []);
  });

  await test('completed requests retain their value and remove the abort listener', async () => {
    const result = { questions: 0 };
    native(() => Promise.resolve(result));
    const { controller, signal, listeners } = monitoredController();
    const request = api('/meta', { signal });
    assert.strictEqual(await request, result);
    assert.equal(listeners.size, 0);
    controller.abort();
    assert.strictEqual(await request, result);
  });

  await test('IPC business failures retain their message without HTTP fallback', async () => {
    native(() => Promise.reject({ code: 'not_found', message: '记录不存在', details: { id: 7 } }));
    const { signal, listeners } = monitoredController();
    await assert.rejects(api('/questions/7', { signal }), error => error.name === 'Error' && error.message === '记录不存在');
    assert.equal(listeners.size, 0);
    native(() => Promise.reject(new Error('IPC disconnected')));
    await assert.rejects(api('/meta'), { name: 'Error', message: 'IPC disconnected' });
    native(() => assert.fail('Unsupported route must not invoke'));
    await assert.rejects(api('/baskets/7/export', { method: 'POST', body: '{}', signal }), /尚未通过桌面迁移验收/);
    assert.equal(listeners.size, 0);
  });

  await test('cancellation during listener registration does not start a request', async () => {
    native(() => assert.fail('Native request should not start'));
    const { controller, signal, listeners } = monitoredController();
    const add = signal.addEventListener.bind(signal);
    signal.addEventListener = (...arguments_) => {
      add(...arguments_);
      controller.abort();
    };
    await assert.rejects(api('/meta', { signal }), isAbort);
    assert.equal(invoked.length, 0);
    assert.equal(listeners.size, 0);
  });

  assert.deepEqual(unhandled, []);
  console.log(`${tested} service cancellation checks passed; native work itself is not interrupted.`);
} finally {
  globalThis.window = previousWindow;
  globalThis.isTauri = previousMarker;
  globalThis.fetch = previousFetch;
  process.off('unhandledRejection', observeUnhandled);
}
