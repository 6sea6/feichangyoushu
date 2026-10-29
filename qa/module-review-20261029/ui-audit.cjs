// Review-only probes. Uses the existing isolated App harness and mocked IPC.
// No real workspace, files selected by the user, or application data are read.
const fs = require('node:fs');
const path = require('node:path');
const Module = require('node:module');
const root = path.resolve(__dirname, '../..');
const originalFile = path.join(root, 'qa/unsaved-exit-20261027/ui.test.cjs');
let source = fs.readFileSync(originalFile, 'utf8').replace(/\r\n/g, '\n');
const marker = '\n try{\n';
if (!source.includes(marker)) throw new Error('Existing isolated harness changed');
source = source.slice(0, source.indexOf(marker));
source += String.raw`
 const filter=process.env.MODULE_AUDIT_ONLY;
 const results=filter?JSON.parse(fs.readFileSync(path.join(process.env.MODULE_AUDIT_OUTPUT,'ui-proof.json'),'utf8')).results.filter(r=>r.name!==filter):[];
 async function probe(name,run){if(filter&&filter!==name)return;try{await run();results.push({name,reproduced:true});console.log('REPRODUCED '+name);}catch(error){results.push({name,reproduced:false,error:String(error.stack||error)});console.error(name,error);}}
 const nav=(page,name)=>page.locator('nav').getByRole('button',{name,exact:true});
 const notes=page=>page.getByPlaceholder('例如：先引导学生寻找等量关系，再讨论两种解法…');
 try{
  await probe('question_save_overwrites_edits_made_while_pending',async()=>{
   const p=await open([]);
   await p.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='question_update')await new Promise(r=>window.__finishQuestionSave=r);return invoke(c,a);};});
   await p.getByRole('button',{name:'查看题目',exact:true}).first().click();await p.getByRole('button',{name:'教学笔记',exact:true}).click();
   await notes(p).fill('提交的笔记');await p.getByRole('button',{name:'保存修改',exact:true}).click();await p.waitForFunction(()=>!!window.__finishQuestionSave);
   await notes(p).fill('保存期间继续输入的笔记');await p.evaluate(()=>window.__finishQuestionSave());
   await p.waitForFunction(()=>window.__questions[1].revision===2);await dirty(p,false);
   assert.equal(await notes(p).inputValue(),'提交的笔记');assert.equal(await p.evaluate(()=>window.__questions[1].notes),'提交的笔记');await p.close();
  });
  await probe('recommendation_navigation_discards_dirty_editor',async()=>{
   const p=await open([]);let dialogs=0;p.on('dialog',async d=>{dialogs++;await d.dismiss();});
   await p.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>c==='recommendations_list'?{items:[window.__questions[2]]}:invoke(c,a);});
   await p.getByRole('button',{name:'查看题目',exact:true}).first().click();await p.getByRole('button',{name:'教学笔记',exact:true}).click();await notes(p).fill('未保存的重要笔记');await dirty(p,true);
   await p.locator('.recommendation').first().click();await p.getByText('QUESTION 0002',{exact:true}).waitFor();await dirty(p,false);
   assert.equal(dialogs,0);assert.equal(await p.evaluate(()=>window.__questions[1].notes),'原笔记');await p.close();
  });
  await probe('basket_picker_discards_dirty_draft',async()=>{
   const p=await open();let dialogs=0;p.on('dialog',async d=>{dialogs++;await d.dismiss();});await nav(p,'组卷题篮').click();
   await p.getByLabel('试卷名称',{exact:true}).fill('尚未保存的试卷');await dirty(p,true);await p.getByLabel(/^已存题篮/).selectOption('1');
   await p.waitForFunction(()=>document.querySelector('.basket-first-row input').value==='已保存的自定义试卷');await dirty(p,false);assert.equal(dialogs,0);
   assert.equal(await p.evaluate(()=>window.__calls.filter(c=>c.command==='baskets_create'||c.command==='baskets_update').length),0);await p.close();
  });
  await probe('restore_retains_old_basket_and_writes_it_over_restored_record',async()=>{
   const p=await open();await nav(p,'组卷题篮').click();await p.getByLabel(/^已存题篮/).selectOption('1');await p.waitForFunction(()=>document.querySelector('.basket-first-row input').value==='已保存的自定义试卷');
   await p.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{
    if(c==='backup_restore_preview')return {preview_id:'a'.repeat(32),filename:'synthetic-backup.zip',counts:{questions:2,baskets:1},warnings:[]};
    if(c==='backup_restore_apply'){window.__baskets={1:{id:1,name:'备份中的另一份试卷',question_ids:[1],settings:{default_score:1,answer_space:1},items:[{question_id:1,score:1,answer_space:1}]}};window.__questions[1]={...window.__questions[1],stem_html:'<p>备份中的另一道题</p>'};return {ok:true};}
    if(c==='backup_restore_cancel')return;
    return invoke(c,a);
   };});
   await nav(p,'设置与备份').click();await p.getByRole('button',{name:'选择备份并预览',exact:true}).click();await p.getByRole('button',{name:'确认恢复',exact:true}).click();await p.getByText('备份恢复完成',{exact:true}).waitFor();
   assert.equal(await p.evaluate(()=>window.__baskets[1].name),'备份中的另一份试卷');await nav(p,'组卷题篮').click();assert.equal(await p.getByLabel('试卷名称',{exact:true}).inputValue(),'已保存的自定义试卷');
   await p.getByRole('button',{name:'保存题篮',exact:true}).click();await p.waitForFunction(()=>window.__baskets[1].name==='已保存的自定义试卷');assert.deepEqual(await p.evaluate(()=>window.__baskets[1].question_ids),[2,1]);await p.close();
  });
  await probe('basket_preview_stays_stale_after_question_edit',async()=>{
   const p=await open([1]);await nav(p,'组卷题篮').click();await p.locator('.basket-question-preview iframe').waitFor();
   await p.locator('.basket-item-heading').getByRole('button',{name:'查看题目 1',exact:true}).click();await p.getByRole('button',{name:'内容与分类',exact:true}).click();await p.getByLabel(/^题干 HTML/).fill('<p>保存后的新题干</p>');await p.getByRole('button',{name:'保存修改',exact:true}).click();await p.waitForFunction(()=>window.__questions[1].revision===2);await dirty(p,false);await p.getByRole('button',{name:'关闭',exact:true}).last().click();
   const preview=await p.locator('.basket-question-preview iframe').getAttribute('srcdoc');assert.ok(preview.includes('独立合成题 1'));assert.ok(!preview.includes('保存后的新题干'));await p.close();
  });
  await probe('one_missing_question_prevents_all_basket_previews',async()=>{
   const p=await open([1,999]);await p.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='question_get'&&a.id===999)throw{code:'not_found',message:'题目不存在'};return invoke(c,a);};});await nav(p,'组卷题篮').click();await p.getByText('题目不存在',{exact:true}).waitFor();
   assert.equal(await p.locator('.basket-question-preview').count(),0);assert.equal(await p.getByText('正在加载题干与题图…',{exact:true}).count(),2);await p.close();
  });
  await probe('failed_mistake_note_save_has_no_dirty_guard',async()=>{
   const p=await open([]);await p.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='mistakes_list')return [{id:1,question_id:1,notes:'原错题笔记',status:'待复习',question:window.__questions[1]}];if(c==='mistakes_update')throw{code:'test_failure',message:'合成笔记保存失败'};return invoke(c,a);};});
   await nav(p,'错题本').click();await p.locator('.mistake-note-text').dblclick();await p.getByRole('textbox',{name:'错题笔记',exact:true}).fill('尚未成功保存的错题笔记');await dirty(p,false);
   await p.getByRole('textbox',{name:'错题笔记',exact:true}).press('Control+Enter');await p.getByText('保存失败：合成笔记保存失败',{exact:true}).waitFor();await dirty(p,false);
   await nav(p,'我的题库').click();await nav(p,'错题本').click();assert.equal(await p.locator('.mistake-note-text').textContent(),'原错题笔记');await p.close();
  });
  const report={scope:'Real React application with isolated mocked Tauri IPC in headless Edge; not native database verification',actual_user_data_touched:false,results,errors};
  fs.writeFileSync(path.join(process.env.MODULE_AUDIT_OUTPUT,'ui-proof.json'),JSON.stringify(report,null,2));
  if(results.some(r=>!r.reproduced)||errors.length)process.exitCode=1;
 }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
`;
process.env.MODULE_AUDIT_OUTPUT = __dirname;
const isolated = new Module(originalFile, module);
isolated.filename = originalFile;
isolated.paths = Module._nodeModulePaths(path.dirname(originalFile));
isolated._compile(source, originalFile);
