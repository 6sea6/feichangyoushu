import test from 'node:test';
import assert from 'node:assert/strict';
import {EventEmitter, once} from 'node:events';
import {browserPage} from './browser.mjs';

const original = {
  id:7, name:'原卷', question_ids:[3,3], settings:{space_mode:'manual',default_score:5,answer_space:3},
  items:[{question_id:'3',score:2,answer_space:1,hint:'第一处'},{question_id:3,score:5,answer_space:4,notes:'第二处'}],
};
const question = {id:3,revision:1,question_type:'选择题',stem_html:'<p>题目</p>',knowledge:[],methods:[]};

async function fixture(t, sourceScore) {
  const baskets = new Map([[7,structuredClone(original)]]);
  let currentQuestion = sourceScore === undefined ? {...question} : {...question, score:sourceScore};
  const writes = [];
  const dispatched = new EventEmitter();
  let gate;
  async function write(command,args) {
    writes.push({command,...args});
    dispatched.emit(command);
    if (gate) await gate.promise;
    if (command === 'question_update') {
      currentQuestion = {...currentQuestion,...args.changes,revision:args.expectedRevision+1};
      return currentQuestion;
    }
    const id = command === 'baskets_create' ? 8 : args.id;
    const result = {...args.patch,id};
    baskets.set(id,result);
    return result;
  }
  const {page,url} = await browserPage(t,{
    questions_list: () => ({items:[currentQuestion],total:1,page:1,page_size:16}),
    question_get: () => currentQuestion,
    questions_get_many: ({ids}) => ids.filter(id => id === currentQuestion.id).map(() => currentQuestion),
    baskets_list: () => [...baskets.values()],
    baskets_get: ({id}) => baskets.get(id),
    baskets_update: args => write('baskets_update',args),
    baskets_create: args => write('baskets_create',args),
    question_update: args => write('question_update',args),
  });
  await page.goto(url);
  return {page, writes, delay() {
    gate = Promise.withResolvers();
    return gate.resolve;
  }, nextWrite(command) {
    return once(dispatched,command,{signal:AbortSignal.timeout(30_000)});
  }};
}

async function openBasket(page) {
  await page.getByRole('button',{name:'组卷题篮'}).click();
  await page.getByLabel('已存题篮').selectOption('7');
  await page.getByRole('button',{name:'另存为'}).waitFor();
}

test('renaming, moving and removing repeated questions retain per-row scores and spaces', async t => {
  const {page,writes,nextWrite} = await fixture(t);
  await openBasket(page);
  const save = async () => {
    const done = nextWrite('baskets_update');
    await page.getByRole('button',{name:'保存题篮'}).click();
    await done;
    await page.getByRole('button',{name:'保存题篮'}).and(page.locator(':enabled')).waitFor();
    return writes.at(-1).patch.items.map(({score,answer_space}) => [score,answer_space]);
  };
  assert.equal(await page.getByLabel('第1题分值').inputValue(), '');
  assert.equal(await page.getByLabel('第2题分值').inputValue(), '');
  await page.getByLabel('试卷名称').fill('仅改名');
  assert.deepEqual(await save(), [[2,1],[5,4]]);
  await page.getByLabel('第1题分值').fill('9');
  await page.getByRole('button',{name:'下移'}).first().click();
  assert.deepEqual(await save(), [[5,4],[9,1]]);
  await page.getByRole('button',{name:'移除题目'}).first().click();
  assert.deepEqual(await save(), [[9,1]]);
  assert.equal(writes.at(-1).patch.complete_items,true);
  assert.deepEqual(writes.at(-1).patch.items,[{question_id:3,score:9,score_source:'manual',answer_space:1,hint:'第一处'}]);

  await page.getByRole('button',{name:'移除题目'}).click();
  assert.deepEqual(await save(), []);
  assert.deepEqual(writes.at(-1).patch.question_ids, []);
  await page.reload();
  await openBasket(page);
  await page.getByText('题篮还是空的',{exact:true}).waitFor();
  assert.equal(await page.getByLabel('试卷名称').inputValue(), '仅改名');
  assert.equal(await page.getByRole('button',{name:'生成并下载'}).isDisabled(), true);
});

test('source exam score is not inherited or locked in basket until manually set', async t => {
  const {page,writes,nextWrite} = await fixture(t, 3);
  await openBasket(page);
  const toggle = page.getByLabel('导出带分值');
  assert.equal(await toggle.isChecked(), false);
  const firstInput = page.getByLabel('第1题分值');
  const secondInput = page.getByLabel('第2题分值');
  assert.equal(await firstInput.inputValue(), '');
  assert.equal(await secondInput.inputValue(), '');
  assert.equal(await firstInput.getAttribute('readonly'), null);
  assert.match(await page.locator('.basket-toolbar .inline-stats').innerText(), /不带分值/);
  await firstInput.fill('4');
  await secondInput.fill('6');
  assert.equal(await toggle.isChecked(), true);
  assert.match(await page.locator('.basket-toolbar .inline-stats').innerText(), /总分\s*10\s*分/);
  const done = nextWrite('baskets_update');
  await page.getByRole('button',{name:'保存题篮'}).click();
  await done;
  assert.equal(writes.at(-1).patch.settings.include_scores, true);
  assert.deepEqual(
    writes.at(-1).patch.items.map(({score,score_source}) => [score,score_source]),
    [[4,'manual'],[6,'manual']],
  );
});

test('include_scores toggle applies uniform section score and previews merged heading', async t => {
  const {page,writes,nextWrite} = await fixture(t, 3);
  await openBasket(page);
  const toggle = page.getByLabel('导出带分值');
  await toggle.check();
  await page.getByLabel('选择题每题分值').fill('3');
  assert.equal(await page.getByLabel('第1题分值').inputValue(), '3');
  assert.equal(await page.getByLabel('第2题分值').inputValue(), '3');
  await page.getByText('一、选择题（每题3分，共6分）').waitFor();
  await toggle.uncheck();
  assert.match(await page.locator('.basket-toolbar .inline-stats').innerText(), /不带分值/);
  const done = nextWrite('baskets_update');
  await page.getByRole('button',{name:'保存题篮'}).click();
  await done;
  assert.equal(writes.at(-1).patch.settings.include_scores, false);
  assert.deepEqual(
    writes.at(-1).patch.items.map(({score,score_source}) => [score,score_source]),
    [[3,'manual'],[3,'manual']],
  );
});

test('save as targets the new copy and retains changes typed before its reply', async t => {
  const {page,writes,delay,nextWrite} = await fixture(t);
  await openBasket(page);
  const release = delay();
  const sent = nextWrite('baskets_create');
  await page.getByRole('button',{name:'另存为'}).click();
  await sent;
  await page.getByLabel('试卷名称').fill('请求发出后输入');
  release();
  await page.getByText('已另存为《原卷（副本）》').waitFor();
  assert.equal(await page.getByLabel('试卷名称').inputValue(),'请求发出后输入');
  assert.equal(await page.getByLabel('已存题篮').inputValue(),'8');
  await page.getByRole('button',{name:'保存题篮'}).click();
  await page.getByText('题篮已保存',{exact:true}).waitFor();
  assert.deepEqual(writes.map(w => [w.command,w.id,w.patch.name]), [
    ['baskets_create',undefined,'原卷（副本）'],['baskets_update',8,'请求发出后输入']]);
});

test('save and continue closes the question only after acknowledging the submitted edits', async t => {
  const {page,writes,delay,nextWrite} = await fixture(t);
  await page.getByRole('button',{name:'查看题目',exact:true}).click();
  const editor = page.getByRole('dialog',{name:'题目详情'});
  await editor.getByRole('button',{name:'内容与分类'}).click();
  const stem = editor.getByLabel('题干 HTML');
  await stem.fill('<p>首次提交</p>');
  const release = delay();
  const sent = nextWrite('question_update');
  await editor.getByRole('button',{name:'保存修改'}).click();
  await sent;
  await stem.fill('<p>继续输入</p>');
  await editor.getByLabel('关闭',{exact:true}).click();
  await page.getByRole('button',{name:'保存并继续'}).click();
  release();
  await page.getByRole('dialog',{name:'处理未保存修改'}).waitFor({state:'hidden'});
  assert.equal(await stem.inputValue(),'<p>继续输入</p>');
  assert.equal(writes.length,1);
  await editor.getByLabel('关闭',{exact:true}).click();
  await page.getByRole('button',{name:'保存并继续'}).click();
  await page.getByText('题目修改已保存',{exact:true}).waitFor();
  await editor.waitFor({state:'hidden',timeout:3000});
  assert.deepEqual(writes.map(w=>[w.expectedRevision,w.changes.stem_html]),[
    [1,'<p>首次提交</p>'],[2,'<p>继续输入</p>']]);
});
