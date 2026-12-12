import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

async function fixturePage(t) {
  const {page, url} = await browserPage(t);
  await page.addInitScript(() => {
    const questions = Array.from({length: 17}, (_, i) => ({
      id: i + 1, revision: 1, stem_html: '<p>题干 ' + (i + 1) + '</p>', knowledge: [], methods: [],
    }));
    const mistakes = questions.map(question => ({
      id: question.id, question_id: question.id, notes: '', question,
    }));
    const leaf = (id, key = String(id)) => ({
      id: key, kind: 'question', question_id: id, question_ids: [id], children: [],
    });
    const group = (id, title, kind, question_ids, children) => ({id, title, kind, question_ids, children});
    const left = group('a', '课程甲', 'course', [2, 1], [
      group('a1', '章节甲', 'chapter', [2, 1], [leaf(2), leaf(1)]),
    ]);
    const right = group('b', '课程乙', 'course', [1, 3], [leaf(1, 'shared'), leaf(3)]);
    const unrelated = group('c', '课程丙', 'course', [4], [leaf(4)]);
    const fixture = window.fixture = {unrelatedReads: 0, previewCounts: []};
    for (const field of ['title', 'question_ids']) {
      const value = unrelated[field];
      Object.defineProperty(unrelated, field, {get() { fixture.unrelatedReads++; return value; }});
    }
    new MutationObserver(() => {
      const count = document.querySelectorAll('.mistake-card .preview-shadow-host').length;
      if (fixture.previewCounts.at(-1) !== count) fixture.previewCounts.push(count);
    }).observe(document, {childList: true, subtree: true});
    window.fixtureCommands = {
      metadata_get: () => ({counts:{questions:17,mistakes:mistakes.length}}),
      catalog_get: () => ({sources:[left,right,unrelated],uncatalogued_count:0}),
      questions_get_many: ({ids}) => ids.map(id => questions[id-1]),
      mistakes_list: () => [...mistakes],
      mistakes_update() { throw Error('笔记暂时无法保存'); },
      mistakes_delete({id}) {
        const index = mistakes.findIndex(item => item.id === id);
        if (index < 0) throw Error('找不到错题');
        mistakes.splice(index,1);
        return {};
      },
    };
  });
  await page.goto(url);
  return page;
}

test('catalog expands locally and updates exactly the affected checks, badges and active rows', async t => {
  const page = await fixturePage(t);
  await page.getByRole('button', {name: '原资料目录', exact: true}).click();
  const tree = page.getByLabel('原资料目录树');
  const row = id => tree.locator(`[data-node-id="${id}"]`);
  const check = id => row(id).getByRole('checkbox').first();
  const expand = id => row(id).locator(':scope > summary').evaluate(summary => summary.click());
  const partial = id => check(id).evaluate(input => input.indeterminate);
  await page.getByLabel('目录勾选1', {exact: true}).waitFor();
  const reads = await page.evaluate(() => window.fixture.unrelatedReads);
  assert.ok(reads > 0);
  await expand('a1');
  await check('1').check();
  assert.equal(await partial('a'), true);
  assert.equal(await partial('a1'), true);
  assert.equal(await partial('b'), true);
  assert.equal(await check('shared').isChecked(), true);
  await check('a1').check();
  assert.equal(await check('a').isChecked(), true);
  assert.equal(await page.getByLabel('目录勾选2', {exact: true}).isChecked(), true);
  await page.getByRole('button', {name: '追加题篮'}).click();
  await row('shared').getByText('已在题篮').waitFor();
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('qinghe-selection'))), [2, 1]);
  await check('a').uncheck();
  assert.equal(await check('shared').isChecked(), false);
  assert.equal(await partial('b'), false);
  await row('shared').getByRole('button', {name: '题 1'}).click();
  assert.match(await row('shared').locator('button').getAttribute('class'), /active/);
  assert.doesNotMatch(await row('a').locator(':scope > summary button').getAttribute('class'), /active/);
  await expand('a');
  await row('1').waitFor({state: 'detached'});
  await expand('a');
  await row('1').waitFor();
  assert.equal(await page.evaluate(() => window.fixture.unrelatedReads), reads);
});

test('mistakes mount four previews per frame, retain selections across pages and clamp the deleted last page', async t => {
  const page = await fixturePage(t);
  await page.getByRole('button', {name: '错题本', exact: true}).click();
  await page.waitForFunction(() => document.querySelectorAll('.mistake-card .preview-shadow-host').length === 16);
  assert.deepEqual(await page.evaluate(() => window.fixture.previewCounts.filter(Boolean)), [4, 8, 12, 16]);
  assert.equal(await page.locator('.mistake-card').count(), 16);
  await page.getByLabel('选中错题2', {exact: true}).check();
  const next = page.getByRole('button', {name: '错题下一页'});
  await page.getByRole('button', {name: '添加错题笔记'}).first().dblclick();
  const note = page.getByRole('textbox', {name: '错题笔记'});
  await note.fill('未保存的笔记');
  await next.click();
  const confirm = page.getByRole('dialog', {name: '处理未保存修改'});
  await confirm.getByRole('button', {name: '取消'}).click();
  assert.equal(await note.inputValue(), '未保存的笔记');
  await next.click();
  await confirm.getByRole('button', {name: '放弃修改并继续'}).click();
  await page.getByLabel('选中错题17', {exact: true}).check();
  assert.equal(await page.locator('.mistake-card').count(), 1);
  await page.getByRole('button', {name: '选中加入题篮（2）'}).click();
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('qinghe-selection'))), [2, 17]);
  await page.getByRole('button', {name: '错题上一页'}).click();
  assert.equal(await page.getByLabel('选中错题2', {exact: true}).isChecked(), true);
  await next.click();
  assert.equal(await page.getByLabel('选中错题17', {exact: true}).isChecked(), true);
  await page.getByRole('button', {name: '删除错题17', exact: true}).click();
  await page.getByRole('dialog', {name: '删除错题'}).getByRole('button', {name: '删除错题', exact: true}).click();
  await page.getByLabel('选中错题16', {exact: true}).waitFor();
  assert.equal(await page.locator('.mistake-card').count(), 16);
  assert.equal(await next.count(), 0);
  assert.equal(await page.getByLabel('选中错题2', {exact: true}).isChecked(), true);
  assert.ok(await page.getByRole('button', {name: '用选中错题组卷（1）'}).isVisible());
});

test('catalog teacher layout is sent only for the teacher edition', async t => {
  const page = await fixturePage(t);
  await page.evaluate(() => { window.exportRequests = []; window.fixtureCommands.export_start = ({request}) => { window.exportRequests.push(request); return null; }; });
  await page.getByRole('button',{name:'原资料目录',exact:true}).click();
  await page.getByLabel('原资料目录树').locator('[data-node-id="a"]').getByRole('checkbox').first().check();
  await page.getByRole('button',{name:'教师版',exact:true}).click();
  await page.getByLabel('打印答案排布').selectOption('end_compact');
  await page.getByRole('button',{name:'选题 Word'}).click();
  await page.waitForFunction(()=>window.exportRequests.length===1);
  await page.getByRole('button',{name:'学生版',exact:true}).click();
  await page.getByRole('button',{name:'选题 PDF'}).click();
  await page.waitForFunction(()=>window.exportRequests.length===2);
  const [teacher, student] = await page.evaluate(()=>window.exportRequests);
  assert.equal(teacher.settings.answer_layout,'end_compact');
  assert.deepEqual([teacher.teacher,student.teacher],[true,false]);
  assert.equal(student.settings.answer_layout,undefined);
});
