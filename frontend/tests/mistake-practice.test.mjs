import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

test('whole-exercise practice shows whole-question evidence and keeps the teacher’s error assessment separate', async t => {
  const {page, url} = await browserPage(t);
  await page.addInitScript(() => {
    const parts = ['第（1）问','第（2）问','第（3）问','第（4）问'];
    const questions = [10,20,30,40].map(id => ({
      id, revision: 2, stem_html: '<p>练习 ' + id + '</p>', plain_text: '练习 ' + id,
      knowledge: [], methods: [], chapter: '根式', lesson: '根式运算',
    }));
    const byId = id => questions.find(q => q.id === id);
    const automatic = {question_id:20, original_scope:'整题', candidate_scope:'整题',
      step:'', state:'auto', source:'auto', original_revision:2, candidate_revision:2,
      question:byId(20), needs_review:false, recommendation_tier:'topic_related',
      recommendation_reason:'共同大知识点：根式；1 个算式字面相同，请核对重印'};
    const list = {mistake_id:1, question_id:10, original_revision:2, mistake_token:'run', version:0,
      error_context_token:'context0',error_context:{cause:'',notes:'代入时漏乘系数',review_notes:[]},
      original_scopes:parts, items:[automatic]};
    let failRead = true;
    window.written = [];
    window.fixtureCommands = {
      questions_list: ({filter}) => {
        const items = filter.q === '#30' ? [byId(30)] : filter.q === '练习' ? questions : [];
        return {items,total:items.length,page:1,page_size:8};
      },
      recommendations_list: () => ({items:[{...byId(10),recommendation_group:'提升',
        recommendation_tier:'text_fallback',recommendation_reason:'题干重合 5 个词项；建议补标知识点'}],total:1,groups:{}}),
      mistakes_list: () => [{id:1, question_id:10, notes:'', question:byId(10)}],
      questions_get_many: ({ids}) => ids.map(byId),
      question_get: ({id}) => byId(id),
      mistake_practice_list: () => {
        if (failRead) { failRead = false; throw Error('读取暂时失败'); }
        return structuredClone(list);
      },
      mistake_practice_update: ({mistakeId,workspaceSession,patch}) => {
        if (window.rejectNextPractice) { window.rejectNextPractice=false; throw Error('推荐版本冲突'); }
        if (workspaceSession!=='fixture' || mistakeId!==1 || patch.mistake_token!=='run' ||
          patch.expected_version!==list.version || patch.candidate_revision!==2 || patch.original_revision!==2)
          throw Error('推荐提交了错误的身份或版本');
        if (patch.assessment && patch.assessment!=='unassessed' &&
          (patch.expected_error_context!=='context0' || !patch.error_basis)) throw Error('缺少判断依据或错因版本');
        window.written.push(structuredClone(patch));
        function hide(item) {
          item.restore_state = item.state;
          item.state = 'hidden'; item.source='teacher';
        }
        const current = list.items.find(it => it.question_id===patch.question_id);
        if (patch.replace_question_id) {
          if (patch.replace_revision!==2) throw Error('替换版本错误');
          hide(list.items.find(it => it.question_id===patch.replace_question_id));
        }
        if (patch.state==='hidden') hide(current);
        else if (patch.state==='auto') Object.assign(current,automatic,{state:'auto',source:'auto'});
        else {
          const corrected = {question:byId(patch.question_id),source:'teacher',needs_review:false,recommendation_tier:'confirmed',
            ...patch};
          if (current) Object.assign(current,corrected); else list.items.push(corrected);
        }
        list.version++;
        return structuredClone(list);
      },
    };
    window.stalePractice = () => {
      Object.assign(list.items[0], {assessment:'mismatch', needs_review:true, assessment_stale:true});
      list.original_scopes = parts.slice(0, 2);
      list.items[0].candidate_scopes = parts.slice(1, 3);
    };
  });
  await page.goto(url);
  const click = (root, name) => root.getByRole('button',{name,exact:true}).click();
  await click(page, '错题本');
  await click(page, '相似练习');
  const panel = page.getByRole('dialog',{name:'相似练习 · 错题 10'});
  await panel.getByRole('alert').getByText(/读取暂时失败/).waitFor();
  assert.equal(await panel.getByText(/没有匹配的练习/).count(),0);
  await click(panel,'重新读取');
  const card = id => panel.getByRole('article',{name:'推荐题 ' + id});
  await card(20).getByText('自动推荐，待核对').waitFor();
  await panel.getByText(/笔记　代入时漏乘系数/).waitFor();
  await card(20).getByText('相关内容参考').waitFor();
  await card(20).getByText(/1 个算式字面相同/).waitFor();
  assert.equal(await card(20).getByText(/共同步骤/).count(),0);
  await click(card(20),'预览候选题 20');
  await card(20).getByRole('region',{name:'题20完整题干'}).waitFor();
  await click(card(20),'整题加入题篮');
  await card(20).getByRole('button',{name:'整题已入题篮'}).waitFor();
  await panel.getByLabel('原错题范围').selectOption('第（4）问');
  await panel.getByText(/第（4）问有效同类证据不足/).waitFor();
  await click(panel,'从本库添加类题');
  let editor = page.getByRole('dialog',{name:'从本库添加类题'});
  assert.equal(await editor.getByLabel('原错题范围').inputValue(),'第（4）问');
  const choose = async (dialog, keyword, id) => {
    await dialog.getByLabel('题干关键词或本库题号').fill(keyword);
    await click(dialog,'搜索题库');
    await click(dialog.locator('.practice-search-result').filter({has:page.getByText('题 ' + id,{exact:true})}), '选用此题');
  };
  await choose(editor,'#30',30);
  await editor.getByLabel('候选题范围').fill('第（2）问');
  await editor.getByLabel('共同关键步骤').fill('令被开方数相等');
  await click(editor,'确认并保存');
  await card(30).getByText('教师已确认').waitFor();
  await panel.getByLabel('原错题范围').selectOption('');
  await click(card(20),'核对并确认');
  editor = page.getByRole('dialog',{name:'校订推荐题'});
  assert.equal(await editor.getByLabel('原错题范围').inputValue(),'整题');
  await editor.getByLabel('与本次错因的对应程度').selectOption('partial');
  assert.ok(await editor.getByRole('button',{name:'确认并保存'}).isDisabled());
  await editor.getByLabel('错因判断依据（必填）').fill('能练代入周长公式，还需要单练系数相乘。');
  await editor.getByLabel('共同关键步骤').fill('两题先化为最简根式');
  await page.evaluate(() => {window.rejectNextPractice=true;});
  await click(editor,'确认并保存');
  await editor.getByRole('alert').getByText(/推荐版本冲突/).waitFor();
  assert.equal(await editor.getByLabel('共同关键步骤').inputValue(),'两题先化为最简根式');
  await click(editor,'确认并保存');
  await card(20).getByText('教师已确认').waitFor();
  await card(20).getByText('能练代入周长公式，还需要单练系数相乘。').waitFor();
  await click(card(20),'替换');
  editor = page.getByRole('dialog',{name:'替换推荐题'});
  await choose(editor,'练习',40);
  await editor.getByLabel('共同关键步骤').fill('化简后确定同类根式');
  await click(editor,'确认并保存');
  await card(40).getByText('教师已确认').waitFor();
  assert.equal(await card(20).count(),0);
  const removed = panel.locator('.practice-removed');
  await removed.locator('summary').click();
  await click(removed,'恢复推荐');
  await card(20).getByText('教师已确认').waitFor();
  await click(card(40),'编辑推荐');
  editor = page.getByRole('dialog',{name:'校订推荐题'});
  await editor.getByLabel('与本次错因的对应程度').selectOption('mismatch');
  await editor.getByLabel('共同关键步骤（可留空）').fill('');
  await editor.getByLabel('错因判断依据（必填）').fill('只练根式化简，学生实际漏乘周长系数。');
  await click(editor,'确认并保存');
  assert.equal(await card(40).count(),0);
  const excluded = panel.locator('details').filter({has:page.locator('summary').filter({hasText:'教师判定不对应本次错因'})});
  await excluded.locator('summary').click();
  await click(excluded,'重新判断');
  editor = page.getByRole('dialog',{name:'校订推荐题'});
  await editor.getByLabel('与本次错因的对应程度').selectOption('full');
  await editor.getByLabel('共同关键步骤',{exact:true}).fill('根据等边图形的周长写出系数。');
  await editor.getByLabel('错因判断依据（必填）').fill('核对第（2）问后发现两题均要求把系数乘到边长上。');
  await click(editor,'确认并保存');
  await card(40).getByText(/完全对应/).waitFor();
  await click(card(40),'移除推荐');
  await click(panel,'关闭');
  await page.evaluate(() => window.stalePractice());
  await click(page,'相似练习');
  await card(20).getByText('错因判断待复核').waitFor();
  await card(20).getByText('两题先化为最简根式').waitFor();
  await click(card(20),'核对并确认');
  editor = page.getByRole('dialog',{name:'校订推荐题'});
  assert.equal(await editor.getByLabel('与本次错因的对应程度').inputValue(),'unassessed');
  await click(editor,'返回');
  await click(card(20),'编辑题目');
  await page.getByRole('dialog',{name:'题目详情'}).waitFor();
  assert.equal(await panel.count(),0);
  const detail = page.getByRole('dialog',{name:'题目详情'});
  await click(detail,'教学笔记');
  await detail.getByText(/提升 · 题干／公式结构参考 · 题干重合 5 个词项；建议补标知识点/).waitFor();
  const saved = await page.evaluate(() => window.written);
  assert.deepEqual(saved.map(p => p.state),['confirmed','confirmed','confirmed','confirmed','confirmed','confirmed','hidden']);
  assert.deepEqual(saved.map(p => p.assessment),['unassessed','partial','unassessed',undefined,'mismatch','full',undefined]);
  assert.equal(saved[2].replace_question_id,20);
  assert.equal(saved[2].replace_revision,2);
});
