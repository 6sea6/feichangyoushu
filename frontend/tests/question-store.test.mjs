import test from 'node:test';
import assert from 'node:assert/strict';
import {createQuestionStore} from '../src/shared/questionStore.ts';

const row=(id,revision=1)=>({id,revision});
const deferred=()=>Promise.withResolvers();

test('overlapping batches share each ID, failures and invalidations are scoped',async()=>{
  const replies=[];
  const store=createQuestionStore(async id=>row(id),ids=>{
    const reply=deferred();replies.push({ids,...reply});return reply.promise;
  });
  const first=store.loadCards([2,1,1]);
  const overlap=store.loadCards([1,3]);
  store.invalidate([2]);
  const fresh=store.loadCards([2]);
  assert.deepEqual(replies.map(reply=>reply.ids),[[2,1],[3],[2]]);
  replies[2].resolve([row(2,3)]);
  replies[1].resolve([]);
  replies[0].resolve([row(2),row(1)]);
  await Promise.all([first,overlap,fresh]);
  assert.equal(store.peek(2).revision,3);
  assert.equal(store.error(3),'题目不存在');
  const retry=store.retry([3]);
  assert.deepEqual(replies[3].ids,[3]);
  replies[3].resolve([row(3)]);
  await retry;
  assert.equal(store.error(3),undefined);
  const pendingList=deferred();
  const snapshot=store.readSnapshot(()=>pendingList.promise,rows=>rows);
  store.invalidate([1]);
  pendingList.resolve([row(1)]);
  await assert.rejects(snapshot,/更新/);
  assert.equal(store.peek(1),undefined);
  assert.equal(store.peek(2).revision,3);
});

test('card and editor projections share versions without losing full detail or derived card fields',async()=>{
  const replies=[];
  const store=createQuestionStore(()=>{const reply=deferred();replies.push(reply);return reply.promise;},async ids=>ids.map(id=>row(id)));
  const seed=value=>store.readSnapshot(async()=>[value],rows=>rows);
  const card={...row(1,2),preview_question_type:'选择题'};
  await seed(card);
  const older=store.detail(1);
  assert.equal(older,store.detail(1));
  replies[0].resolve({...row(1),latex:'old'});
  await assert.rejects(older,/更新/);
  const latest=store.detail(1);
  replies[1].resolve({...row(1,2),latex:'x',source_pages:['original']});
  await latest;
  await seed(row(1));
  assert.equal(store.peek(1),card);
  assert.equal((await store.detail(1)).latex,'x');
  await seed({...row(1,3),preview_question_type:'综合题'});
  const next=store.detail(1);
  replies[2].resolve({...row(1,3),latex:'y'});
  assert.equal((await next).latex,'y');
  store.rememberDetail({...row(1,4),latex:'z'});
  await assert.rejects(seed(row(1,3)),/更新/);
  assert.equal(store.peek(1),undefined);
});

test('removed basket IDs release their pending reads; a shared active page retains its IDs',async()=>{
  const batch=deferred(), list=deferred();
  const store=createQuestionStore(async id=>row(id),()=>batch.promise);
  const basket=store.selection(true), page=store.selection();
  basket([1,2,3]);page([1]);
  const loading=store.loadCards([1,2,3]);
  const snapshot=store.readSnapshot(()=>list.promise,rows=>rows);
  basket([3]);
  batch.resolve([row(1),row(2),row(3)]);list.resolve([row(2)]);
  await Promise.all([loading,snapshot]);
  assert.equal(store.peek(1).id,1);
  page([]);
  assert.equal(store.peek(1),undefined);
  assert.equal(store.peek(2),undefined);
  assert.equal(store.peek(3).id,3);
  basket([]);
  assert.equal(store.peek(3),undefined);
});

test('workspace replacement discards outstanding batches, lists, editor reads and late saves',async()=>{
  const batch=deferred(), list=deferred(), detail=deferred();
  const store=createQuestionStore(()=>detail.promise,()=>batch.promise);
  const loading=store.loadCards([1]);
  const editor=store.detail(1);
  const snapshot=store.readSnapshot(()=>list.promise,rows=>rows);
  store.dispose();
  store.rememberDetail(row(1,4));
  batch.resolve([row(1)]); detail.resolve(row(1)); list.resolve([row(1)]);
  await Promise.all([loading,assert.rejects(editor,/更新/),assert.rejects(snapshot,/更新/)]);
  assert.equal(store.peek(1),undefined);
  await assert.rejects(store.detail(1),/更新/);
});
