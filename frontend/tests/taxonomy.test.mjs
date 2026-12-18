import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

test('legacy knowledge UI is removed across workspace and cards display V2 preview models', async t => {
  const q = {
    id: 12,
    source_key: 'exercise',
    revision: 3,
    knowledge: ['旧知识点不应展示'],
    methods: [],
    preview_models: ['因式分解概念与公因式辨析', '提公因式法分解因式'],
    stem_html: '<p>星轮练习</p>',
    plain_text: '星轮练习',
    difficulty: 3,
    reviewed: false,
    answer_reviewed: false,
  };
  let taxonomyCalls = 0;
  const {page, url} = await browserPage(t, {
    taxonomy_list: () => { taxonomyCalls++; return []; },
    questions_list: () => ({items: [q], total: 1, page: 1, page_size: 16}),
    question_get: () => q,
    retrieval_question: ({id}) => ({
      id,
      source_key: q.source_key,
      expected_revision: q.revision,
      content_digest: 'a'.repeat(64),
      asset_hashes: {},
      answer_digest: 'b'.repeat(64),
      scopes: ['整题'],
      profile: null,
      draft: null,
      model_labels: q.preview_models,
      teacher_answer_html: null,
    }),
  });
  const click = (name, root = page) => root.getByRole('button', {name, exact: true}).click();
  await page.goto(url);

  // 1. Library search placeholder & card tags use V2 models, not legacy knowledge
  await page.getByPlaceholder('搜索题号、教材节名、模型或俗称').waitFor();
  await page.getByText('因式分解概念与公因式辨析', {exact: true}).waitFor();
  assert.equal(await page.getByText('旧知识点不应展示').count(), 0);
  await page.getByText('更多筛选', {exact: true}).click();
  assert.equal(await page.getByText('旧知识点（兼容）').count(), 0);

  // 2. Curriculum workspace stays clean with 0 taxonomy_list calls
  await click('教材内容与归位');
  await page.getByRole('heading', {name: '教材内容与归位'}).waitFor();
  assert.equal(await page.getByText('兼容区：原知识点与方法词表').count(), 0);
  assert.equal(await page.getByRole('button', {name: '新建词条'}).count(), 0);
  assert.equal(taxonomyCalls, 0);

  // 3. Question editor shows V2 model pills and no legacy knowledge section
  await click('我的题库');
  await click('查看题目');
  const dialog = page.getByRole('dialog', {name: '题目详情'});
  await dialog.getByText('提公因式法分解因式', {exact: true}).waitFor();
  assert.equal(await dialog.getByText('旧知识点不应展示').count(), 0);
  await click('内容与分类', dialog);
  assert.equal(await dialog.getByText('旧知识点与方法（兼容）').count(), 0);
  assert.equal(await dialog.getByText('从词表选知识点').count(), 0);
  assert.equal(taxonomyCalls, 0);
});

test('library search dropdown displays fuzzy/alias suggestions and applies selection', async t => {
  const q = {
    id: 24,
    source_key: 'ym:1',
    revision: 1,
    knowledge: [],
    methods: [],
    preview_models: ['单直线反射最短路径'],
    stem_html: '<p>最短路径练习</p>',
    plain_text: '最短路径练习',
    difficulty: 3,
    reviewed: false,
    answer_reviewed: false,
  };
  const seenQueries = [];
  const {page, url} = await browserPage(t, {
    questions_list: ({filter}) => {
      seenQueries.push(filter.q || '');
      const suggestions = filter.q === '将军饮马'
        ? [
            {
              kind: 'model',
              id: 'reflection_shortest',
              label: '单直线反射最短路径',
              display: '单直线反射最短路径',
              matched_alias: '将军饮马',
              match_kind: 'alias',
              count: 25,
            },
          ]
        : [];
      return {items: [q], total: 1, page: 1, page_size: 16, suggestions};
    },
  });
  await page.goto(url);
  const input = page.getByLabel('搜索题目');
  await input.fill('将军饮马');
  const listbox = page.getByRole('listbox', {name: '搜索建议'});
  await listbox.waitFor();
  await listbox.getByText('俗称：将军饮马', {exact: true}).waitFor();
  await listbox.getByText('25 题', {exact: true}).waitFor();
  await listbox.getByRole('option').first().click();
  assert.equal(await input.inputValue(), '单直线反射最短路径');
  assert.equal(await listbox.count(), 0);
  assert.ok(seenQueries.includes('单直线反射最短路径'));
});
