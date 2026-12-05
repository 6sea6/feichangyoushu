import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

test('teachers maintain vocabulary, inspect candidates, recover from a batch conflict and pick tags in the editor', async t => {
  const term=(id,kind,name,parent_id=null)=>({id,kind,name,parent_id,aliases:[],former_names:[],curriculum_tier:null,weight_tier:null,active:true});
  const terms=[term('d','domain','本地领域'),term('t','topic','本地主题','d'),term('g','method_group','方法分组')];
  const q={id:12,source_key:'exercise',revision:3,knowledge:['已有自由标签'],methods:[],stem_html:'<p>星轮练习</p>',plain_text:'星轮练习',difficulty:3,reviewed:false,answer_reviewed:false};
  let reject=true,submitted,edit;
  const {page,url}=await browserPage(t,{
    taxonomy_list:()=>terms,
    taxonomy_create:({workspaceSession,term})=>{assert.equal(workspaceSession,'fixture');terms.push(term);return {ok:true};},
    taxonomy_update:({workspaceSession,termId,term})=>{assert.equal(workspaceSession,'fixture');terms[terms.findIndex(t=>t.id===termId)]=term;return {ok:true};},
    taxonomy_reverse_lookup:({request})=>{assert.equal(request.term_id,terms.at(-1).id);assert.deepEqual(request.keywords,['星轮']);return {total:1,items:[{question:q,reasons:['整题命中检索词项：星轮']}]};},
    questions_batch_tag:args=>{submitted=args;if(reject){reject=false;throw Error('版本冲突，整批未写入');}return {changed_ids:[q.id]};},
    questions_list:()=>({items:[q],total:1,page:1,page_size:16}),
    question_get:()=>q,
    question_update:({changes})=>{edit=changes;return {...q,...changes,revision:4};},
  });
  const click=(name,root=page)=>root.getByRole('button',{name,exact:true}).click();
  await page.goto(url);await click('教材内容与归位');await page.getByText('兼容区：原知识点与方法词表',{exact:true}).click();await click('新建词条');
  let dialog=page.getByRole('dialog',{name:'新建词条'});
  await dialog.getByLabel('名称',{exact:true}).fill('星轮练习');
  await click('保存词条',dialog);
  await page.getByRole('heading',{name:'星轮练习'}).waitFor();await click('编辑词条');
  dialog=page.getByRole('dialog',{name:'编辑词条'});
  await dialog.getByLabel('名称',{exact:true}).fill('星轮观察');
  await dialog.getByLabel(/别名/).fill('旋转、转动');await click('保存词条',dialog);
  await page.getByRole('heading',{name:'星轮观察'}).waitFor();
  assert.deepEqual(terms.at(-1).aliases,['旋转','转动']);
  await page.getByLabel('补充关键词').fill('星轮');
  for(let i=0;i<2;i++){
    await click('反查旧库');await page.getByText('整题命中检索词项：星轮').waitFor();
    assert.ok(await page.getByRole('button',{name:'安全批量补标（0）'}).isDisabled());
    await page.getByLabel('选择题 12').check();await click('安全批量补标（1）');
    if(i===0)await page.getByRole('alert').filter({hasText:'版本冲突'}).waitFor();
  }
  await page.getByText('已为 1 道题补标。').waitFor();
  assert.deepEqual(submitted,{workspaceSession:'fixture',request:{targets:[{id:12,source_key:'exercise',expected_revision:3}],knowledge:{add:[terms.at(-1).id]}}});
  await click('解题方法');await click('新建词条');
  dialog=page.getByRole('dialog',{name:'新建词条'});
  await dialog.getByLabel('名称',{exact:true}).fill('分类观察');
  await dialog.getByLabel('方法权重',{exact:true}).selectOption('weak');
  await dialog.getByLabel('课程分级',{exact:true}).selectOption('extension');
  await click('保存词条',dialog);await page.getByRole('heading',{name:'分类观察'}).waitFor();
  await page.locator('.taxonomy-detail').getByText('弱方法 · 拓展 · 启用').waitFor();
  await click('编辑词条');dialog=page.getByRole('dialog',{name:'编辑词条'});
  await dialog.getByLabel('启用词条').uncheck();await click('保存词条',dialog);
  await page.locator('.taxonomy-detail').getByText('弱方法 · 拓展 · 停用').waitFor();
  assert.equal(await page.getByRole('button',{name:'反查旧库'}).count(),0);
  await click('我的题库');await click('查看题目');
  dialog=page.getByRole('dialog',{name:'题目详情'});await click('内容与分类',dialog);await dialog.getByText('旧知识点与方法（兼容）',{exact:true}).click();await click('从词表选知识点',dialog);
  await dialog.getByLabel('检索有效词条').fill('旋转');await click('星轮观察 · 细考点 · 核心',dialog);
  await click('从词表选方法',dialog);assert.equal(await dialog.getByRole('button',{name:/分类观察/}).count(),0);
  await click('保存修改',dialog);await page.getByText('题目修改已保存',{exact:true}).waitFor();
  assert.deepEqual(edit,{knowledge:['已有自由标签','星轮观察']});
});
