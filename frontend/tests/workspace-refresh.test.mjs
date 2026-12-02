import test from 'node:test';
import assert from 'node:assert/strict';
import {browserPage} from './browser.mjs';

async function setup(t, traceRenders=false) {
  const {page,url}=await browserPage(t);
  if(traceRenders){
    // Instrument the rendered components after Vite has stripped their TS types.
    const tracedModules = new Map([
      ['/src/App.tsx', 'WorkspaceApp'],
      ['/src/features/library/Library.tsx', 'Library'],
      ['/src/features/import/Imports.tsx', 'Imports'],
      ['/src/features/mistakes/Mistakes.tsx', 'Mistakes'],
      ['/src/components/Preview.tsx', 'BasketQuestionPreview'],
    ]);
    await page.route(url=>tracedModules.has(url.pathname),async route=>{
      const response=await route.fetch();
      const name=tracedModules.get(new URL(route.request().url()).pathname);
      const declaration=new RegExp(`function ${name}\\d*\\([^)]*\\)\\s*\\{`);
      const body=(await response.text()).replace(declaration,match=>
        match+`window.renderCounts['${name}']=(window.renderCounts['${name}']||0)+1;`);
      await route.fulfill({response,body});
    });
  }
  await page.addInitScript(()=>{
    window.renderCounts={};
    const makeQuestion=id=>({id,revision:1,stem_html:'<p>原题 '+id+'</p>',knowledge:[],methods:[]});
    const questions=new Map([1,2].map(id=>[id,makeQuestion(id)]));
    const mistakes=new Set([1]);
    window.calls=[];
    window.fixtureCommands={
      metadata_get: () => ({counts:{questions:2,mistakes:mistakes.size}}),
      async questions_list({filter}) {
        if(filter.q==='慢查询') await new Promise(resolve=>{window.releaseSearch=resolve;});
        return {items:[...questions.values()],total:2,page:1,page_size:16};
      },
      catalog_get: () => ({sources:[{kind:'course',id:'course',title:'资料',children:[],question_ids:[1,2]}],uncatalogued_count:0}),
      questions_get_many: ({ids}) => ids.map(id=>questions.get(id)),
      question_get({id}) {
        if(window.failOpen) throw new Error('打开失败');
        return questions.get(id);
      },
      question_update({id,changes}) {
        const current=questions.get(id);
        const result={...current,...changes,revision:current.revision+1};
        questions.set(id,result);
        return result;
      },
      mistakes_list: () => [...mistakes].map(id=>({id,question_id:id,notes:'',question:questions.get(id)})),
      mistakes_create({patch}) {
        const id=patch.question_id;
        mistakes.add(id);
        return {id,question_id:id,notes:'',question:questions.get(id)};
      },
    };
  });
  await page.goto(url);
  await page.getByRole('region',{name:'题2完整题干'}).waitFor();
  return page;
}

const nav=(page,name)=>page.getByRole('navigation').getByRole('button',{name,exact:true}).click();
const settle=page=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
const dataCalls=page=>page.evaluate(()=>window.calls.filter(([name])=>
  ['metadata_get','catalog_get','questions_list','questions_get_many','mistakes_list','baskets_list'].includes(name)
).map(([name,args])=>name==='questions_get_many'?[name,args.ids]:name));
const reset=page=>page.evaluate(()=>{window.calls.length=0;});

test('mutations invalidate only affected views and hidden changes coalesce until shown',async t=>{
  const page=await setup(t);
  await nav(page,'错题本');
  await page.getByLabel('错题1完整题干').waitFor();
  await nav(page,'我的题库');
  await page.getByRole('button',{name:'原资料目录',exact:true}).click();
  const catalog=page.locator('.source-catalog');
  const second=catalog.locator('.question-card').nth(1);
  await second.getByText('原题 2').waitFor();
  await second.getByRole('button',{name:'查看题目'}).click();
  const detail=page.getByRole('dialog',{name:'题目详情'});
  await reset(page);
  await detail.getByRole('button',{name:'加入错题本'}).click();
  await page.waitForFunction(()=>document.querySelector('nav [aria-label="错题本"] b')?.textContent==='2');
  assert.deepEqual(await dataCalls(page),['metadata_get']);
  await detail.getByLabel('关闭',{exact:true}).click();
  await nav(page,'错题本');
  await page.getByLabel('错题2完整题干').waitFor();
  assert.deepEqual(await dataCalls(page),['metadata_get','mistakes_list']);

  await nav(page,'资料导入');
  await reset(page);
  await page.evaluate(async()=>{
    const {commands}=await import('/src/service.ts');
    for(const revision of [1,2]){
      await commands.question_update({id:2,expectedRevision:revision,changes:{stem_html:'<p>修改 '+revision+'</p>'}});
    }
  });
  await settle(page);
  assert.deepEqual(await dataCalls(page),[]);
  await nav(page,'我的题库');
  await second.getByText('修改 2').waitFor();
  assert.deepEqual(await dataCalls(page),[['questions_get_many',[2]]]);
  await page.getByRole('button',{name:'题目列表',exact:true}).click();
  await page.locator('.question-grid:visible').getByText('修改 2').waitFor();
  await nav(page,'错题本');
  await page.locator('.mistake-card').getByText('修改 2').waitFor();
  assert.deepEqual(await dataCalls(page),[['questions_get_many',[2]],'questions_list','mistakes_list']);

  await nav(page,'我的题库');
  await reset(page);
  const search=page.getByLabel('搜索题目');
  await search.fill('慢查询');
  await page.waitForFunction(()=>typeof window.releaseSearch==='function');
  await search.fill('');
  await page.locator('.question-grid[aria-busy="false"]:visible').getByText('修改 2').waitFor();
  assert.deepEqual(await dataCalls(page),['questions_list']);
  await page.evaluate(()=>window.releaseSearch());
});

test('notices and unrelated selection changes skip resident views and mistake previews',async t=>{
  const page=await setup(t,true);
  await nav(page,'资料导入');
  await nav(page,'错题本');
  await page.getByLabel('错题1完整题干').waitFor();
  await settle(page);
  const counts=()=>page.evaluate(()=>({...window.renderCounts}));
  const before=await counts();
  for(const name of ['WorkspaceApp','Library','Imports','Mistakes','BasketQuestionPreview'])assert.ok(before[name],name);
  await page.evaluate(()=>{window.failOpen=true;});
  await page.getByRole('button',{name:'查看题目 1'}).click();
  const notice=page.getByRole('alert').filter({hasText:'打开失败'});
  await notice.getByLabel('关闭提示').click();
  await settle(page);
  assert.deepEqual(await counts(),before);
  await page.getByLabel('选中错题1').check();
  await page.getByRole('button',{name:'加入题篮',exact:true}).click();
  await page.getByRole('button',{name:'已入题篮',exact:true}).waitFor();
  const after=await counts();
  assert.ok(after.Mistakes>before.Mistakes);
  assert.equal(after.Imports,before.Imports);
  assert.equal(after.BasketQuestionPreview,before.BasketQuestionPreview);
});
