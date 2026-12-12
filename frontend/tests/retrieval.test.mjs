import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';
const note='【AI参考解析（待教师审核）】';
const base={id:7,source_key:'fixture',revision:2,stem_html:'<p>练习题干</p>',answer_html:'',knowledge:[],methods:[],difficulty:3};
test('pending draft is separate from the official editor, adoption sends identity/digest/generation and removes note',async t=>{
 let q={...base},state='pending',request;
 const {page,url}=await browserPage(t,{
  questions_list:()=>({items:[q],total:1,page:1,page_size:16}),question_get:()=>q,
  retrieval_question:()=>({id:7,source_key:'fixture',expected_revision:q.revision,content_digest:'a'.repeat(64),scopes:['整题'],profile:null,draft:{state,profile_revision:3,draft:{html:'<p>解：待审推导</p>',origin:'no_reference_solve',verification:'self_checked'}},teacher_answer_html:state==='pending'?`<p>${note}</p><p>解：待审推导</p>`:q.answer_html}),
  solution_review:args=>{request=args;state='adopted';q={...q,answer_html:args.request.html,revision:3,answer_reviewed:true};return {ok:true,state};},
 });
 await page.goto(url);await page.getByRole('button',{name:'查看题目',exact:true}).click();
 await page.getByText('展开教师参考解析',{exact:true}).click();
 await page.getByRole('region',{name:'教师参考解析预览',exact:true}).getByText(note,{exact:true}).waitFor();
 await page.getByRole('button',{name:'答案与 LaTeX',exact:true}).click();
 await page.getByRole('region',{name:'教师版待审解析预览',exact:true}).getByText(note,{exact:true}).waitFor();
 await page.getByText('编辑后审核采纳',{exact:true}).click();await page.getByLabel('AI解析HTML').fill('<p>解：教师修订</p>');await page.getByRole('button',{name:'审核采纳（去掉 AI 备注）',exact:true}).click();
 await page.getByText('已采纳为正式答案',{exact:true}).waitFor();
 assert.equal(request.workspaceSession,'fixture');assert.equal(request.request.expected_revision,2);assert.equal(request.request.profile_revision,3);assert.equal(request.request.content_digest,'a'.repeat(64));assert.equal(request.request.html,'<p>解：教师修订</p>');
 assert.equal(await page.getByRole('region',{name:'教师版待审解析预览',exact:true}).count(),0);
});
test('sidecar import shows conflicts and repeat counts without writing official answers',async t=>{
 let conflict=true,applied=0;
 const {page,url}=await browserPage(t,{
  taxonomy_list:()=>[],
  retrieval_preview:()=>({sidecar:{format:'math-bank-retrieval',version:1,entries:[]},plan:{token:'preview',conflicts:conflict?1:0,items:[{id:7,source_key:'fixture',status:conflict?'conflict':'usable',has_draft:true,reasons:[]}]}}),
  retrieval_apply:args=>{assert.equal(args.token,'preview');assert.equal(args.workspaceSession,'fixture');applied++;return {applied:1,unchanged:0};},
 });
 await page.goto(url);await page.getByRole('button',{name:'教材内容与归位',exact:true}).click();await page.getByText('导入离线检索描述与 AI 参考解析',{exact:true}).click();
 await page.getByRole('button',{name:'选择检索描述文件'}).click();await page.getByText('题 7：版本冲突 · 含 AI 解析草稿',{exact:true}).waitFor();assert.equal(await page.getByRole('button',{name:'确认导入',exact:true}).isDisabled(),true);
 conflict=false;await page.getByRole('button',{name:'选择检索描述文件'}).click();await page.getByRole('button',{name:'确认导入',exact:true}).click();await page.getByRole('status').filter({hasText:'已导入 1 题'}).waitFor();assert.equal(applied,1);
});
