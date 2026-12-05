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
