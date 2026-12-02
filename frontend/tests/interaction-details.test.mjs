import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

test('out-of-order dialog removal locks scrolling until the final close', async t => {
  const {page,url} = await browserPage(t);
  // Use the normal Vite entry to install the React refresh preamble.
  await page.goto(url);
  await page.evaluate(async () => {
    const root = document.createElement('div');
    document.querySelector('#root').id = 'workspace-root';
    root.id = 'root';
    document.body.append(root);
    await import('/tests/modal-layers-fixture.tsx');
  });
  await page.getByRole('button',{name:'打开上层'}).click();
  await page.getByRole('button',{name:'卸载底层'}).click();
  await page.getByRole('dialog',{name:'底层'}).waitFor({state:'detached'});
  const overflow = () => page.evaluate(() => document.body.style.overflow);
  assert.equal(await overflow(), 'hidden');
  await page.keyboard.press('Escape');
  await page.getByRole('dialog',{name:'上层'}).waitFor({state:'detached'});
  assert.equal(await overflow(), 'scroll');
});

test('duplicate adds keep one row and the settings shortcut targets its own panel', async t => {
  const question = {id:3,revision:1,stem_html:'<p>题目</p>',knowledge:[],methods:[]};
  const {page,url} = await browserPage(t,{
    questions_list: () => ({items:[question],total:1,page:1,page_size:16}),
    question_get: () => question,
    questions_get_many: () => [question],
  });
  await page.goto(url);
  await page.getByRole('button',{name:'查看题目',exact:true}).click();
  const dialog = page.getByRole('dialog',{name:'题目详情'});
  await dialog.getByRole('button',{name:'加入题篮',exact:true}).click();
  await dialog.getByRole('button',{name:'已入题篮',exact:true}).click();
  await page.getByText('该题已在题篮中',{exact:true}).waitFor();
  await dialog.getByLabel('关闭',{exact:true}).click();
  await page.getByRole('button',{name:'组卷题篮'}).click();
  assert.equal(await page.getByRole('button',{name:'移除题目'}).count(),1);
  const panel = page.locator('details.basket-settings');
  await panel.evaluate(el => {
    const unrelated = document.createElement('details');
    unrelated.className = 'basket-settings';
    unrelated.id = 'other-settings';
    el.before(unrelated);
  });
  await page.getByRole('button',{name:'组卷设置',exact:true}).click();
  assert.equal(await page.locator('details.basket-settings:not(#other-settings)').evaluate(el=>el.open),true);
  assert.equal(await page.locator('#other-settings').evaluate(el=>el.open),false);
});
