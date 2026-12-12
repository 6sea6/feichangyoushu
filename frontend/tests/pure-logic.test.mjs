import test from 'node:test';
import assert from 'node:assert/strict';
import {appendQuestions, paperFromBasket, paperState} from '../src/basketDraft.ts';
import {createCatalogCache} from '../src/catalogCache.ts';
import {createTaskPanelState, reduceTaskPanel} from '../src/desktopTaskState.ts';
import {createPreviewSession} from '../src/usePreviewSession.ts';

test('legacy basket preserves each occurrence, including zero score and zero answer space', () => {
  const {rows,settings} = paperFromBasket({question_ids:[4,4],items:[
    {question_id:'4',score:0,answer_space:0}, {question_id:4,score:9,answer_space:2},
  ]});
  assert.notEqual(rows[0].key,rows[1].key);
  assert.equal(appendQuestions(rows,[4]),rows);
  const result = paperState('测试',appendQuestions(rows,[6,6]),settings);
  assert.deepEqual(result.items.map(r=>[r.question_id,r.score,r.answer_space]),[[4,0,0],[4,9,2],[6,undefined,3]]);
});

test('a failed stale catalog read cannot evict the current navigation request', async () => {
  const replies = [];
  const cache = createCatalogCache(()=>{const reply=Promise.withResolvers();replies.push(reply);return reply.promise;});
  const old = cache.catalog();
  assert.equal(cache.catalog(),old);
  cache.invalidateCatalog();
  const fresh = cache.catalog();
  replies[0].reject(new Error('old'));
  await assert.rejects(old,/old/);
  assert.equal(cache.catalog(),fresh);
  replies[1].resolve('new');
  assert.equal(await fresh,'new');
});

test('terminal tasks survive stale snapshots and saved output paths deduplicate on Windows', () => {
  const task = {id:1,task_id:'a',status:'running'};
  let state = reduceTaskPanel(createTaskPanelState(),{type:'progress',task:{...task,status:'failed'}});
  state = reduceTaskPanel(state,{type:'snapshot',startedAt:0,tasks:[task]});
  assert.equal(state.tasks[0].status,'failed');
  for (const [output_id,saved_path] of [['1','D:/Work/Test.pdf'],['2','d:\\work\\test.pdf']]) {
    state = reduceTaskPanel(state,{type:'saved',output:{output_id,saved_path}});
  }
  assert.deepEqual(state.outputs.map(o=>o.output_id),['2']);
});

test('preview sessions cancel superseded and late tokens, preserve picker cancellation and consume applied tokens', () => {
  const cancelled = [];
  const session = createPreviewSession(token=>cancelled.push(token));
  const first = session.begin();
  assert.ok(session.accept(first,'one'));
  const picker = session.begin();
  assert.equal(session.accept(picker,undefined),false);
  const last = session.begin();
  assert.equal(session.accept(picker,'late'),false);
  assert.ok(session.accept(last,'two'));
  assert.equal(session.accept(first,'two'),false);
  session.consume();
  session.dispose();
  assert.equal(session.current(last),false);
  assert.equal(session.accept(last,'after-unmount'),false);
  assert.deepEqual(cancelled,['late','one','after-unmount']);
});

test('unsaved-change navigation waits for the previous action and recovers after rejection', async () => {
  // Resolve the application's extensionless TypeScript imports with its existing Vite loader.
  const {createServer} = await import('vite');
  const {fileURLToPath} = await import('node:url');
  const server = await createServer({
    root:fileURLToPath(new URL('../',import.meta.url)), configFile:false, logLevel:'error',
    server:{middlewareMode:true,watch:null,hmr:false}, optimizeDeps:{noDiscovery:true},
  });
  try {
    const {coordinateUnsaved,hasUnsavedChanges} = await server.ssrLoadModule('/src/unsavedChanges.ts');
    assert.equal(hasUnsavedChanges(),false);
    const order = [];
    const gate = Promise.withResolvers();
    const started = Promise.withResolvers();
    const first = coordinateUnsaved(async()=>{
      order.push('first');
      started.resolve();
      await gate.promise;
      throw new Error('failed to open');
    });
    const second = coordinateUnsaved(()=>{order.push('second');});
    await started.promise;
    assert.deepEqual(order,['first']);
    gate.resolve();
    await assert.rejects(first,/failed to open/);
    assert.equal(await second,true);
    assert.deepEqual(order,['first','second']);
  } finally {
    await server.close();
  }
});
