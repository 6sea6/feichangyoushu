import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

test('library and basket share cards, editor loads full records and invalidates them by ID', async t => {
  const card = {id:4,revision:1,stem_html:'<p>在两个视图中查看这一题</p>',knowledge:[],methods:[],difficulty:2};
  let revision = 1;
  let batches = 0;
  let details = 0;
  const {page,url} = await browserPage(t,{
    questions_list: () => ({items:[{...card,revision}],total:1,page:1,page_size:16}),
    questions_get_many: ({ids}) => {batches++;return ids.includes(4)?[{...card,revision}]:[];},
    question_get: ({id}) => {
      assert.equal(id,4);
      details++;
      return {...card,revision,source_pages:[{id:'source',html:'<p>原始页面 '+revision+'</p>'}]};
    },
  });
  await page.goto(url);
  await page.getByLabel('选中题目4').check();
  await page.getByRole('button',{name:'组卷题篮',exact:true}).click();
  const basket=page.locator('.basket-items');
  await basket.getByText('在两个视图中查看这一题',{exact:true}).waitFor();
  assert.equal(batches,0);
  const dialog=page.getByRole('dialog',{name:'题目详情'});
  async function inspect(expectedRevision) {
    await basket.getByRole('button',{name:'查看题目 4',exact:true}).click();
    await dialog.getByText('查看来源原稿',{exact:true}).click();
    const frame=dialog.frameLocator('iframe[title="来源原稿第1页"]');
    await frame.getByText('原始页面 '+expectedRevision,{exact:true}).waitFor();
    await dialog.getByLabel('关闭',{exact:true}).click();
  }
  await inspect(1);
  await inspect(1);
  assert.equal(details,1);
  revision=2;
  await page.evaluate(()=>window.dispatchEvent(new CustomEvent('math-questions-changed',{detail:{ids:[4]}})));
  await basket.getByText('在两个视图中查看这一题',{exact:true}).waitFor();
  await inspect(2);
  assert.equal(details,2);
});
