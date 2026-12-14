import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

test('legacy vocabulary panel is removed from curriculum workspace while editor tag picker remains functional', async t => {
  const term=(id,kind,name,parent_id=null,extra={})=>({id,kind,name,parent_id,aliases:[],former_names:[],curriculum_tier:null,weight_tier:null,active:true,...extra});
  const terms=[
    term('d','domain','本地领域'),
    term('t','topic','本地主题','d'),
    term('s','subtopic','星轮观察','t',{aliases:['旋转','转动'],curriculum_tier:'core'}),
    term('g','method_group','方法分组'),
    term('m1','method','分类观察','g',{weight_tier:'weak',curriculum_tier:'extension',active:false}),
  ];
  const q={id:12,source_key:'exercise',revision:3,knowledge:['已有自由标签'],methods:[],stem_html:'<p>星轮练习</p>',plain_text:'星轮练习',difficulty:3,reviewed:false,answer_reviewed:false};
  let taxonomyCalls=0,edit;
  const {page,url}=await browserPage(t,{
    taxonomy_list:()=>{taxonomyCalls++;return terms;},
    questions_list:()=>({items:[q],total:1,page:1,page_size:16}),
    question_get:()=>q,
    question_update:({changes})=>{edit=changes;return {...q,...changes,revision:4};},
  });
  const click=(name,root=page)=>root.getByRole('button',{name,exact:true}).click();
  await page.goto(url);
  await click('教材内容与归位');
  await page.getByRole('heading',{name:'教材内容与归位'}).waitFor();
  assert.equal(await page.getByText('兼容区：原知识点与方法词表').count(),0);
  assert.equal(await page.getByRole('button',{name:'新建词条'}).count(),0);
  assert.equal(taxonomyCalls,0);

  await click('我的题库');
  await click('查看题目');
  const dialog=page.getByRole('dialog',{name:'题目详情'});
  await click('内容与分类',dialog);
  await dialog.getByText('旧知识点与方法（兼容）',{exact:true}).click();
  await click('从词表选知识点',dialog);
  await dialog.getByLabel('检索有效词条').fill('旋转');
  await click('星轮观察 · 细考点 · 核心',dialog);
  await click('从词表选方法',dialog);
  assert.equal(await dialog.getByRole('button',{name:/分类观察/}).count(),0);
  await click('保存修改',dialog);
  await page.getByText('题目修改已保存',{exact:true}).waitFor();
  assert.deepEqual(edit,{knowledge:['已有自由标签','星轮观察']});
});
