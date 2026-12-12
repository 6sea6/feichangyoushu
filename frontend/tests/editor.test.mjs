import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage, workspaceImage} from './browser.mjs';

test('question editor previews and saves individual pages, keeps managed media and isolates answers', async t => {
  const picture = '/assets/' + 'a'.repeat(64) + '.png';
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jHfoAAAAASUVORK5CYII=', 'base64');
  const pages = [{id:'one',html:'<p>第一问</p>'},{id:'two',html:
    '<p>第二问</p><math><mfrac><mn>1</mn><mn>2</mn></mfrac></math>' +
    '<table><caption>测量值</caption><tr><td>3</td></tr></table><img alt="示意图" src="' + picture + '">'}];
  let question = {id:3, revision:2, source_key:'fixture', pages, stem_html:'旧的汇总正文',
    answer_html:'<p>参考答案</p><div class="answer-key"><p>B</p></div><math><mrow><mi>A</mi><mo>(</mo><mo>−</mo><mn>1</mn><mo>)</mo><mo>∥</mo><mi>HL</mi></mrow></math><svg viewBox="0 0 160 80"><path d="M0 0 L160 80"/></svg><a href="/manual">说明</a><input value="普通表单">',
    knowledge:[],methods:[],difficulty:3};
  let patch;
  const {page, url} = await browserPage(t, {
    questions_list: () => ({items:[question],total:1,page:1,page_size:16}),
    question_get: () => question,
    question_update(args) {
      patch = args;
      question = {...question,...args.changes,revision:3};
      return question;
    },
  });
  await page.route(workspaceImage(picture), route => route.fulfill({contentType:'image/png',body:png}));
  await page.goto(url);
  await page.getByRole('button',{name:'查看题目',exact:true}).first().click();
  const dialog = page.getByRole('dialog');
  const click = name => dialog.getByRole('button',{name,exact:true}).click();
  await click('内容与分类');
  assert.equal(await dialog.getByLabel('题干 HTML',{exact:true}).count(), 0);
  await dialog.getByLabel('第 1 页 HTML').fill('<p>已改第一问</p>');
  await click('题目预览');
  await dialog.getByText('已改第一问',{exact:true}).waitFor();
  assert.equal(await dialog.locator('math mfrac').count(), 1);
  assert.equal(await dialog.locator('table caption').textContent(), '测量值');
  await dialog.getByAltText('示意图').evaluate(img => img.decode());
  await dialog.getByText('展开参考答案').click();
  const frame = dialog.getByRole('region',{name:'答案预览',exact:true});
  await frame.getByText('参考答案').waitFor();
  assert.equal(await frame.locator('.answer-body').evaluate(e => getComputedStyle(e).overflowY), 'auto');
  assert.equal(await frame.locator('a,input').count(), 0);
  assert.equal(await frame.locator('.answer-key').textContent(),'答案：B');
  assert.equal(await frame.locator('mi').first().getAttribute('mathvariant'),'normal');
  assert.equal(await frame.locator('mi').first().evaluate(el=>getComputedStyle(el).fontStyle),'italic');
  assert.equal(await frame.locator('mi').last().evaluate(el=>getComputedStyle(el).fontStyle),'normal');
  assert.equal(await frame.locator('mo[form="prefix"]').getAttribute('rspace'),'0em');
  assert.match(await frame.locator('mo.parallel-symbol').evaluate(el=>getComputedStyle(el).fontFamily),/SimSun/);
  const image = await frame.locator('.answer-body svg').boundingBox();
  assert.ok(image && image.width > 0 && Math.abs(image.width / image.height - 2) < 0.01);
  const dirty = () => page.evaluate(async () => (await import('/src/unsavedChanges.ts')).hasUnsavedChanges());
  assert.equal(await dirty(), true);
  await click('保存修改');
  await page.getByText('题目修改已保存',{exact:true}).waitFor();
  assert.deepEqual(patch, {id:3,workspaceSession:'fixture',expectedRevision:2,changes:{pages:[{id:'one',html:'<p>已改第一问</p>'},pages[1]]}});
  assert.equal(await dirty(), false);
  await dialog.getByLabel('关闭',{exact:true}).click();
  await page.getByRole('button',{name:'查看题目',exact:true}).first().click();
  await dialog.getByText('已改第一问',{exact:true}).waitFor();
  await click('答案与 LaTeX');
  const answer = dialog.getByLabel('参考答案 HTML');
  await answer.fill('<p>开头</p><p>末尾</p>');
  await answer.evaluate(e => e.setSelectionRange(9,9));
  await click('三行全等左大括号');
  assert.match(await answer.inputValue(), /^<p>开头<\/p><math.*<\/math><p>末尾<\/p>$/);
  const preview = dialog.getByRole('region',{name:'答案编辑预览'});
  assert.equal(await preview.locator('mtable mtr').count(),3);
  await click('分式方程检验块');
  assert.match(await answer.inputValue(), /<\/math><p>检验：当 /);
  await click('内容与分类');
  await dialog.getByLabel('第 2 页 HTML').fill('<p>临时修改</p>');
  await dialog.getByLabel('关闭',{exact:true}).click();
  await page.getByRole('button',{name:/放弃/}).click();
  await dialog.waitFor({state:'hidden'});
  assert.equal(await dirty(), false);
});

test('catalogue defers loading, shares requests and reloads after invalidation', async t => {
  const {page, url} = await browserPage(t);
  await page.route('**/blank', route => route.fulfill({contentType:'text/html',body:'<!doctype html>'}));
  await page.goto(url + 'blank');
  const counts = await page.evaluate(async () => {
    const {createCatalogCache} = await import('/src/catalogCache.ts');
    let catalog = 0, questions = 0;
    const {createQuestionStore} = await import('/src/shared/questionStore.ts');
    const cache = createCatalogCache(async () => ++catalog);
    const store = createQuestionStore(async id => {questions++;return {id};},async()=>[]);
    const before = [catalog,questions];
    await Promise.all([cache.catalog(),cache.catalog(),store.detail(1),store.detail(1)]);
    await store.detail(1);
    const cached = [catalog,questions];
    cache.invalidateCatalog();
    store.invalidate();
    await Promise.all([cache.catalog(),store.detail(1)]);
    return [before,cached,[catalog,questions]];
  });
  assert.deepEqual(counts, [[0,0],[1,1],[2,2]]);
});
