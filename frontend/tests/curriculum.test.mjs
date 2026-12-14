import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';
const nodes=[
 {id:'edition',parent_id:null,kind:'edition',title:'人教版',order:0},
 {id:'book',parent_id:'edition',kind:'volume',title:'八年级上册',order:0},
 {id:'practice',parent_id:'book',kind:'integrated_practice',title:'最短路径问题',printed_page:94,order:9400},
];
const q={id:7,source_key:'weekend',revision:4,chapter:'周末作业',lesson:'综合练习',stem_html:'<p>原题内容</p>',knowledge:[],methods:[],difficulty:3};
const info={question_id:7,source_key:'weekend',question_revision:4,binding_revision:2,lesson_key:'lesson',lesson_revision:1,placements:[],scopes:['整题'],unassigned:true};
test('curriculum is the primary workspace, safe placement retains versions and legacy tools stay collapsed',async t=>{
 let requests=[],fail=true;
 const {page,url}=await browserPage(t,{
  curriculum_tree:()=>({nodes,revision:1}),curriculum_question:()=>info,
  questions_list:()=>({items:[q],total:1,page:1,page_size:20}),taxonomy_list:()=>[],
  curriculum_place:args=>{requests.push(args);if(fail){fail=false;throw Error('归位版本冲突');}return {ok:true,count:1};},
 });
 await page.goto(url);await page.getByRole('button',{name:'教材内容与归位',exact:true}).click();
 await page.getByRole('heading',{name:'教材内容与归位'}).waitFor();assert.equal(await page.getByRole('button',{name:'新建词条'}).isVisible(),false);
 const picker=page.getByRole('group',{name:'勾选题目的归位目标'});
 await picker.getByLabel('归位目标第1级').selectOption('book');await picker.getByLabel('归位目标第2级').selectOption('practice');
 await page.getByRole('checkbox',{name:/题 7/}).check();await page.getByRole('button',{name:'归位所选题（1）',exact:true}).click();await page.getByRole('alert').filter({hasText:'版本冲突'}).waitFor();
 assert.deepEqual(requests[0],{workspaceSession:'fixture',request:{targets:[{id:7,source_key:'weekend',expected_revision:4,expected_binding_revision:2}],scope:'整题',node_ids:['practice'],reset:false}});
 await page.getByRole('button',{name:'刷新',exact:true}).click();await page.getByRole('checkbox',{name:/题 7/}).check();await page.getByRole('button',{name:'归位所选题（1）',exact:true}).click();await page.getByRole('status').filter({hasText:'已保存 1 道题'}).waitFor();
});
test('empty similarity does not fetch or present curriculum browsing until requested',async t=>{
 let browsed=0;
 const {page,url}=await browserPage(t,{curriculum_tree:()=>({nodes,revision:1}),questions_list:()=>({items:[q],total:1,page:1,page_size:16}),questions_get_many:()=>[q],curriculum_browse:()=>{browsed++;return {items:[],message:''};}});
 await page.goto(url);await page.getByRole('button',{name:'相似练习',exact:true}).click();
 const panel=page.getByRole('dialog',{name:'相似练习 · 题 7'});await panel.getByText('有效目标与结构证据不足，暂不推荐。可主动浏览同教材内容。',{exact:true}).waitFor();assert.equal(browsed,0);
 await panel.getByText('主动浏览同教材内容（不保证同类）',{exact:true}).click();await panel.getByText('尚无同教材内容，可先为题目归位。',{exact:true}).waitFor();assert.equal(browsed,1);
});

test('curriculum workspace fixes layout, pagination clamp, partial failures, tree UX, confirmation, lazy loading and event precision',async t=>{
 const richNodes=[
  {id:'edition',parent_id:null,kind:'edition',title:'人教版',order:0},
  {id:'vol8a',parent_id:'edition',kind:'volume',title:'八年级上册',order:1},
  {id:'ch12',parent_id:'vol8a',kind:'chapter',code:'第12章',title:'全等三角形',printed_page:31,order:10},
  {id:'s12_1',parent_id:'ch12',kind:'section',code:'12.1',title:'全等三角形',printed_page:32,order:11},
  {id:'sum12',parent_id:'ch12',kind:'summary',title:'小结',printed_page:54,order:19},
  {id:'ch14',parent_id:'vol8a',kind:'chapter',code:'第14章',title:'整式的乘法',printed_page:95,order:20},
  {id:'sum14',parent_id:'ch14',kind:'summary',title:'小结',printed_page:123,order:29},
 ];
 const makeQ=id=>({id,source_key:`sk-${id}`,revision:1,chapter:'周末卷',lesson:'综合练',stem_html:`<p>题干内容 ${id}</p>`,plain_text:`题干内容 ${id}`,knowledge:[],methods:[],difficulty:3});
 let page2Active=true,taxonomyCalls=0,metaCalls=0,lessonCalls=0,browseCalls=0,failId=2;
 const {page,url}=await browserPage(t,{
  metadata_get:()=>{metaCalls++;return {counts:{questions:22,mistakes:0},question_types:['选择题'],chapters:['周末卷'],lessons:['综合练'],knowledge:['旧知'],methods:[]};},
  curriculum_tree:()=>({nodes:richNodes,revision:1}),
  taxonomy_list:()=>{taxonomyCalls++;return [];},
  questions_list:({filter})=>{
   if(filter.curriculum_unassigned===false&&filter.curriculum_node==='sum12')return {items:[makeQ(1)],total:1,page:1,page_size:20};
   if(filter.page===2){
    return page2Active?{items:[makeQ(21)],total:21,page:2,page_size:20}:{items:[],total:20,page:2,page_size:20};
   }
   return {items:[makeQ(1),makeQ(2)],total:page2Active?21:20,page:1,page_size:20};
  },
  curriculum_question:({id})=>{
   if(id===failId)throw Error('临时读取失败');
   return {question_id:id,source_key:`sk-${id}`,question_revision:1,binding_revision:1,lesson_key:'l-1',lesson_revision:1,placements:id===1?[{scope:'整题',node_id:'sum12',origin:'question_explicit'}]:[],scopes:['整题'],unassigned:id!==1};
  },
  curriculum_place:()=>{page2Active=false;return {ok:true,count:1};},
  curriculum_bind_lesson:()=>{lessonCalls++;return {ok:true,count:20};},
  curriculum_browse:()=>{browseCalls++;return {items:[makeQ(1)],message:''};},
  question_get:({id})=>makeQ(id),
 });
 await page.setViewportSize({width:1366,height:900});
 await page.goto(url);
 // 1. Library sticky filter bar stays compact even with 3-level CurriculumPicker selected
 await page.getByLabel('教材内容第1级').selectOption('vol8a');
 await page.getByLabel('教材内容第2级').selectOption('ch12');
 await page.getByLabel('教材内容第3级').selectOption('s12_1');
 const filterBox=await page.locator('.compact-filters').boundingBox();
 const selectBox=await page.getByLabel('教材内容第3级').boundingBox();
 assert.ok(filterBox&&filterBox.height<110,`expected compact filter bar < 110px, got ${filterBox?.height}`);
 assert.ok(selectBox&&selectBox.width<240&&selectBox.height<=42,`expected compact curriculum select, got ${selectBox?.width}x${selectBox?.height}`);

 // 2. Enter curriculum workspace: legacy taxonomy compatibility section is removed (0 taxonomy_list calls) & checkboxes stay compact
 await page.getByRole('button',{name:'教材内容与归位',exact:true}).click();
 await page.getByRole('heading',{name:'教材内容与归位'}).waitFor();
 assert.equal(await page.getByText('兼容区：原知识点与方法词表').count(),0);
 assert.equal(taxonomyCalls,0);
 const cbBox=await page.getByRole('checkbox',{name:/题 1/}).boundingBox();
 assert.ok(cbBox&&cbBox.width<=24,`expected checkbox <= 24px wide, got ${cbBox?.width}`);

 // 3. Duplicate "小结" shows full parent breadcrumb; single-card info failure keeps other cards usable
 await page.getByText('八年级上册 › 第12章 全等三角形 › 小结').waitFor();
 await page.getByText('归位信息读取失败：临时读取失败').waitFor();
 assert.equal(await page.getByRole('checkbox',{name:/题 1/}).isDisabled(),false);
 assert.equal(await page.getByRole('checkbox',{name:/题 2/}).isDisabled(),true);
 failId=0;
 await page.locator('.curriculum-card-error').getByRole('button',{name:'重试'}).click();
 await page.locator('.curriculum-card').nth(1).getByText('待归位：尚无明确教材归属').waitFor();
 assert.equal(await page.getByRole('checkbox',{name:/题 2/}).isDisabled(),false);

 // 4. Select-all + Lesson-level confirmation dialog (cancel does not write, confirm writes)
 await page.getByRole('checkbox',{name:'全选本页'}).check();
 assert.equal(await page.getByRole('button',{name:'归位所选题（2）',exact:true}).isDisabled(),true);
 await page.getByRole('checkbox',{name:/题 2/}).uncheck();
 const group=page.getByRole('group',{name:'勾选题目的归位目标'});
 await group.getByLabel('归位目标第1级').selectOption('vol8a');
 await group.getByLabel('归位目标第2级').selectOption('ch12');
 await group.getByLabel('归位目标第3级').selectOption('sum12');
 await page.getByText(/按来源课时批量操作/).click();
 await page.getByRole('button',{name:'将所选题的来源课时默认归位',exact:true}).click();
 const confirmDialog=page.getByRole('dialog',{name:'确认按来源课时批量默认归位'});
 await confirmDialog.getByRole('button',{name:'取消',exact:true}).click();
 assert.equal(lessonCalls,0);
 await page.getByRole('button',{name:'将所选题的来源课时默认归位',exact:true}).click();
 await page.getByRole('button',{name:'确认批量归位整课',exact:true}).click();
 await page.getByRole('status').filter({hasText:'共保存 20 道题'}).waitFor();
 assert.equal(lessonCalls,1);

 // 5. Last page emptying after placement clamps back to page 1 and does not refetch metadata
 const metaBeforePlace=metaCalls;
 await page.getByRole('button',{name:'下一页',exact:true}).first().click();
 await page.getByRole('checkbox',{name:/题 21/}).check();
 await page.getByRole('button',{name:'归位所选题（1）',exact:true}).click();
 await page.getByRole('checkbox',{name:/题 1/}).waitFor();
 assert.equal(metaCalls,metaBeforePlace);

 // 6. Tree interaction: clicking branch expands & highlights; leaf shows page badge without fake <details>
 await page.locator('.curriculum-tree-panel .curriculum-tree-node',{hasText:'八年级上册'}).click();
 await page.locator('.curriculum-tree-panel .curriculum-tree-node',{hasText:'第12章 全等三角形'}).click();
 const leafBtn=page.locator('.curriculum-tree-panel .curriculum-tree-node',{hasText:/小结.*P\.54/});
 await leafBtn.click();
 assert.equal(await leafBtn.getAttribute('aria-current'),'true');
 assert.equal(await page.locator('.curriculum-tree-panel details').count(),0);

 // 7. CurriculumBrowse stays alive & auto-reloads when expanded and placement changes
 await page.getByRole('button',{name:'查看题目',exact:true}).first().click();
 const editor=page.getByRole('dialog',{name:'题目详情'});
 await editor.getByRole('button',{name:'教学笔记',exact:true}).click();
 await editor.getByText('主动浏览同教材内容（不保证同类）',{exact:true}).click();
 await editor.locator('.curriculum-browse').getByText('题 1',{exact:true}).waitFor();
 assert.equal(browseCalls,1);
 await editor.getByText('教材归属（独立保存）',{exact:true}).click();
 const qGroup=editor.locator('.curriculum-question');
 await qGroup.getByLabel('教材内容第1级').selectOption('vol8a');
 await qGroup.getByLabel('教材内容第2级').selectOption('ch12');
 await qGroup.getByLabel('教材内容第3级').selectOption('sum12');
 await qGroup.getByRole('button',{name:'保存教材归属',exact:true}).click();
 await qGroup.getByRole('status').filter({hasText:'已保存「整题」的教材归属'}).waitFor();
 await page.waitForFunction(()=>true);
 await editor.locator('.curriculum-browse').getByText('题 1',{exact:true}).waitFor();
 assert.ok(browseCalls>=2,`expected expanded CurriculumBrowse to auto-reload, calls=${browseCalls}`);
});
