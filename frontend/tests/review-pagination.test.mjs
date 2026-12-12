import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

test('content review retains confirmations across pages, defers the original and enforces preview expiry', async t => {
  const {page, url} = await browserPage(t);
  const fields = {knowledge:[], methods:[], difficulty:2, answer_html:'<p>原答案</p>', latex:'', notes:''};
  const questions = Array.from({length:21}, (_, index) => ({
    id:index+1, expected_revision:1, stem_html:'<p>原题</p>', changed_fields:['answer_html'],
    before:fields, after:{...fields, answer_html:'<p>新答案</p>'}, answer_changed:true,
  }));
  await page.addInitScript(questions => {
    let batch = 0;
    window.fixtureCommands = {
      content_preview: () => ({preview_id:String(++batch),expires_in:90,count:questions.length,questions}),
      content_cancel: () => null,
      content_apply({patch}) {
        window.savedReview = patch;
        return {updated:patch.reviewed_ids.length};
      },
    };
  }, questions);
  await page.clock.install();
  await page.goto(url);
  await page.waitForFunction(() => window.hasFixtureListener('task-progress'));
  await page.evaluate(() => window.emitFixtureEvent('task-progress',
    {id:1,task_id:'review',kind:'content_preview',status:'failed',stage:'预览失败'}));
  await page.getByRole('button', {name:'后台任务'}).click();
  await page.getByRole('button', {name:'重新预览'}).click();
  const preview = page.getByRole('button', {name:'选择填写结果并预览'});
  const save = page.getByRole('button', {name:'确认并保存填写内容'});
  await preview.click();
  const rows = page.locator('.content-review');
  const pager = page.getByRole('navigation', {name:'核对题目分页'});
  await rows.first().waitFor();
  assert.equal(await rows.count(), 20);
  assert.equal(await rows.getByRole('region',{name:/当前答案|填写后答案/}).count(), 40);
  const original = rows.first().locator('iframe[title="题1原题对照"]');
  const summary = rows.first().getByText('对照原题、图片与续页');
  await summary.click();
  await original.waitFor();
  await summary.click();
  await original.waitFor({state:'detached'});
  await rows.first().getByRole('checkbox').check();
  await pager.getByRole('button', {name:'下一页'}).click();
  assert.equal(await rows.count(), 1);
  await rows.getByRole('checkbox').check();
  await page.getByText(/已确认 2 \/ 21 道题/).waitFor();
  assert.equal(await save.isDisabled(), true);
  await pager.getByRole('button', {name:'上一页'}).click();
  assert.equal(await rows.first().getByRole('checkbox').isChecked(), true);
  await rows.locator('input:not(:checked)').evaluateAll(boxes => boxes.forEach(box => box.click()));
  await page.getByText(/已确认 21 \/ 21 道题/).waitFor();
  assert.equal(await save.isEnabled(), true);
  await page.clock.fastForward(31_000);
  await page.getByText(/有效期剩余 1 分钟/).waitFor();
  await page.clock.fastForward(60_000);
  await page.getByText('预览已过期，请重新选择文件').waitFor();
  assert.equal(await save.isDisabled(), true);
  assert.equal(await rows.first().getByRole('checkbox').isDisabled(), true);
  await pager.getByRole('button', {name:'下一页'}).click();
  await preview.click();
  await page.getByText(/已确认 0 \/ 21 道题/).waitFor();
  assert.equal(await rows.count(), 20);
  await rows.getByRole('checkbox').evaluateAll(boxes => boxes.forEach(box => box.click()));
  await pager.getByRole('button', {name:'下一页'}).click();
  await rows.getByRole('checkbox').check();
  await save.click();
  await page.getByText('已人工确认并保存 21 道题目').waitFor();
  assert.deepEqual(await page.evaluate(() => window.savedReview), {
    preview_id:'2', reviewed_ids:questions.map(q => q.id), answer_reviewed_ids:[],
  });
});
