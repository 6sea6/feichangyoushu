import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

async function mistakesPage(t, {metaError} = {}) {
  const mistake = {id: 1, question_id: 3, cause: '', notes: '', status: ''};
  const {page, url} = await browserPage(t, {
    metadata_get() {
      if (metaError) throw Object.assign(new Error(metaError.message), {code:'invalid_input', details:{errors:metaError.errors}});
      return {counts:{mistakes:1}};
    },
    question_get() { throw new Error('无法打开题目'); },
    questions_get_many: () => [],
    mistakes_list: () => [mistake],
    mistakes_update({patch}) {
      mistake.notes = patch.notes;
      return mistake;
    },
  });
  await page.clock.install();
  await page.goto(url);
  await page.getByRole('button', {name: '错题本', exact: true}).click();
  await page.getByRole('button', {name: '查看题目 3'}).waitFor();
  return {page, mistake};
}

test('multiline errors stay readable until dismissed and success expires after display', async t => {
  const {page} = await mistakesPage(t, {metaError: {
    message: '校验失败', errors: [{id: 3, field: '题干', message: '缺少内容'}],
  }});
  const alert = page.getByRole('alert');
  const message = alert.locator('span');
  assert.equal(await message.innerText(), '校验失败\n题 3 · 题干：缺少内容');
  await page.getByRole('button', {name: '查看题目 3'}).click();
  await page.clock.fastForward(6000);
  assert.match(await message.innerText(), /校验失败/);
  await alert.getByRole('button', {name: '关闭提示'}).click();
  await alert.getByText('无法打开题目').waitFor();
  await page.getByRole('button', {name: '加入题篮', exact: true}).click();
  await alert.getByRole('button', {name: '关闭提示'}).click();
  const success = page.getByRole('status').filter({hasText: '已加入题篮'});
  await success.waitFor();
  await page.clock.fastForward(5000);
  await success.waitFor({state: 'hidden'});
});

test('mistake notes support tabbing, keyboard activation and pointer double-click', async t => {
  const {page, mistake} = await mistakesPage(t);
  const empty = page.getByRole('button', {name: '添加错题笔记'});
  await page.getByRole('button', {name: '删除错题3'}).focus();
  await page.keyboard.press('Tab');
  assert.equal(await empty.evaluate(button => document.activeElement === button), true);
  await page.keyboard.press('Enter');
  const editor = page.getByRole('textbox', {name: '错题笔记'});
  assert.equal(await editor.evaluate(input => document.activeElement === input), true);
  await editor.fill('注意符号');
  await editor.press('Control+Enter');
  const note = page.getByRole('button', {name: '编辑错题笔记：注意符号'});
  await note.waitFor();
  assert.equal(mistake.notes, '注意符号');
  await note.press('Space');
  assert.equal(await editor.inputValue(), '注意符号');
  await editor.press('Tab');
  await note.click();
  assert.equal(await editor.count(), 0);
  await note.dblclick();
  assert.equal(await editor.inputValue(), '注意符号');
});
