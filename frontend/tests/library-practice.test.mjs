import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

const exercise = id => ({
  id, source_key: 'exercise-' + id, revision: 1, difficulty: 3, reviewed: true,
  chapter: '分式与方程', lesson: '应用', knowledge: [], methods: [],
  stem_html: '<p>题干 ' + id + '</p>',
  pages: [{id:'first', html:'<p>第一问 ' + id + '</p>'}, {id:'second', html:'<p>第二问 ' + id + '</p>'}],
});
const click = (root, name) => root.getByRole('button', {name,exact:true}).click();

async function fixture(t, handlers = {}) {
  const {page,url} = await browserPage(t, {
    questions_list: () => ({items:[exercise(1),exercise(2)],total:2,page:1,page_size:16}),
    catalog_get: () => ({sources:[{id:'course',kind:'course',title:'原资料',question_ids:[4],children:[]}],uncatalogued_count:0}),
    questions_get_many: ({ids}) => ids.map(exercise),
    question_get: ({id}) => exercise(id),
    mistakes_list: () => [{id:8,question_id:1,notes:'',question:exercise(1)}],
    ...handlers,
  });
  await page.goto(url);
  return page;
}

test('both library views open ranked whole exercises, filter, preview, add to the shared basket and edit', async t => {
  const reads = [];
  let releaseFirst, hold = true;
  const firstRequest = new Promise(resolve => { releaseFirst = resolve; });
  let reason = '命中细考点与强方法', empty = false;
  const page = await fixture(t, {
    recommendations_list: async ({questionId,limit}) => {
      reads.push([questionId,limit]);
      if (hold) { await firstRequest; throw Error('临时读取失败'); }
      const items = empty ? [] : [
        {...exercise(2), recommendation_tier:'focused', recommendation_group:'巩固', recommendation_reason:reason},
        {...exercise(3), recommendation_tier:'topic_related', recommendation_group:'同类', recommendation_reason:'共享大知识点'},
        {...exercise(5), recommendation_tier:'text_fallback', recommendation_group:'提升', recommendation_reason:'题干与公式骨架相似，建议补标'},
      ];
      return {items,groups:{},total:items.length};
    },
  });
  for (const [view, source] of [['题目列表',1], ['原资料目录',4]]) {
    await click(page,view);
    const card = page.locator('article.question-card:visible').first();
    await click(card,'相似练习');
    const panel = page.getByRole('dialog',{name:'相似练习 · 题 ' + source});
    if (source === 1) {
      await panel.getByRole('status').waitFor();
      hold = false;
      releaseFirst();
      await panel.getByRole('alert').filter({hasText:'临时读取失败'}).waitFor();
      await click(panel,'重新读取');
    }
    await click(panel,'预览原题 ' + source);
    await panel.getByText('第二问 ' + source,{exact:true}).waitFor();
    const filter = panel.getByLabel('难度分组');
    await panel.getByText('题干／公式结构参考',{exact:true}).waitFor();
    assert.equal(await panel.getByRole('article').count(),3);
    for (const [group,id,tier] of [['提升',5,'题干／公式结构参考'],['同类',3,'相关内容参考'],['巩固',2,'共同任务与条件候选']]) {
      await filter.selectOption(group);
      await panel.getByRole('article',{name:'推荐题 ' + id}).getByText(tier,{exact:true}).waitFor();
      assert.equal(await panel.getByRole('article').count(),1);
    }
    const candidate = panel.getByRole('article',{name:'推荐题 2'});
    if (source === 1) {
      reason = '更新后的细考点';
      await page.evaluate(() => window.dispatchEvent(new CustomEvent('math-questions-changed',{detail:{ids:[2],catalog:false,metadata:false}})));
      await candidate.getByText(reason,{exact:true}).waitFor();
      assert.equal(await filter.inputValue(),'巩固');
      await click(candidate,'整题加入题篮');
    }
    assert.ok(await candidate.getByRole('button',{name:'整题已入题篮'}).isDisabled());
    await click(candidate,'预览候选题 2');
    await candidate.getByText('第二问 2',{exact:true}).waitFor();
    await click(candidate,'编辑题目');
    const editor = page.getByRole('dialog',{name:'题目详情'});
    await editor.getByText('QUESTION 0002',{exact:true}).waitFor();
    assert.equal(await panel.count(),0);
    await editor.getByLabel('关闭',{exact:true}).click();
    if (source === 1) assert.ok(await page.getByLabel('选中题目2',{exact:true}).isChecked());
  }
  empty = true;
  await click(page.locator('.catalog-question-list article').first(),'相似练习');
  await page.getByText('有效目标与结构证据不足，暂不推荐。可主动浏览同教材内容。',{exact:true}).waitFor();
  assert.deepEqual([...new Set(reads.map(([id])=>id))],[1,4]);
  assert.ok(reads.every(([,limit])=>limit===12));
});

test('checkboxes and question numbers share a center line in the list, source catalog and mistake book', async t => {
  const page = await fixture(t);
  for (const width of [1280,520]) {
    await page.setViewportSize({width,height:860});
    await click(page.getByRole('navigation'),'我的题库');
    for (const view of ['题目列表','原资料目录','错题本']) {
      await click(view==='错题本' ? page.getByRole('navigation') : page,view);
      const heading = page.locator(view==='错题本' ? '.mistake-card-heading:visible' : '.question-card-top:visible').first();
      const box = async locator => {await locator.waitFor(); return locator.boundingBox();};
      const number = await box(heading.locator('.question-id'));
      const center = rect => rect.y + rect.height/2;
      const check = heading.getByRole('checkbox');
      const visibleCheck = heading.locator('.checkbox span');
      const controls = [check, ...(await visibleCheck.count() ? [visibleCheck] : [])];
      if(view==='错题本') controls.push(heading.locator('.item-title'));
      for (const control of controls) {
        const delta = Math.abs(center(await box(control)) - center(number));
        assert.ok(delta<=1.5,`${view} at ${width}px: center difference ${delta}px`);
        t.diagnostic(`${view} · ${width}px · ${delta}px`);
      }
      if (view!=='错题本') {
        const actions = heading.locator('.question-card-actions');
        const practice = await box(actions.getByRole('button',{name:'相似练习'}));
        const difficulty = await box(actions.locator('.difficulty'));
        const open = await box(actions.getByRole('button',{name:'查看题目'}));
        assert.ok(practice.x+practice.width<=difficulty.x && difficulty.x+ difficulty.width<=open.x);
        assert.ok(Math.abs(center(practice)-center(open))<=1.5);
      }
    }
  }
});
