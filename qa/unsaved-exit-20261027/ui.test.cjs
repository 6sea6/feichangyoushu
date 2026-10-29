const assert=require('node:assert/strict');
const fs=require('node:fs');const path=require('node:path');const{createRequire}=require('node:module');
const{build}=createRequire(path.resolve(__dirname,'../../frontend/package.json'))('esbuild');
const{chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');

(async()=>{
 const bundle=await build({stdin:{contents:`import React from'react';import{createRoot}from'react-dom/client';import App from'./src/App';import{hasUnsavedChanges,saveUnsavedChanges,synchronizeUnsavedState}from'./src/unsavedChanges';window.__isDirty=hasUnsavedChanges;window.__saveAll=saveUnsavedChanges;window.__sync=synchronizeUnsavedState;createRoot(document.getElementById('root')).render(React.createElement(App));`,resolveDir:path.resolve(__dirname,'../../frontend')},bundle:true,write:false,format:'iife',jsx:'automatic',define:{'process.env.NODE_ENV':'"production"'}});
 const browser=await chromium.launch({channel:'msedge',headless:true});const errors=[];
 const settle=page=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
 const dirty=async(page,value)=>{await page.waitForFunction(value=>window.__isDirty()===value,value);await page.evaluate(()=>window.__sync());assert.equal(await page.evaluate(()=>window.__nativeDirty),value);};
 const close=page=>page.evaluate(()=>window.__emit('close-requested'));
 const exits=page=>page.evaluate(()=>window.__calls.filter(c=>c.command==='app_exit').length);
 async function open(selected=[1,2]){
  const page=await browser.newPage({viewport:{width:1440,height:1000}});page.setDefaultTimeout(5000);page.on('pageerror',error=>errors.push(error.message));await page.goto('about:blank');
  await page.evaluate(selected=>{
   globalThis.isTauri=true;window.__calls=[];window.__callbacks={};window.__listeners={};window.__nativeDirty=true;window.__busy=false;window.__failSave=false;window.__deferSave=false;window.__deferNative=false;window.__writes=[];window.__nativeInFlight=0;window.__maxNativeInFlight=0;
   const question=id=>({id,revision:1,stem_html:`<p>独立合成题 ${id}：计算并说明理由。</p>`,group:'回归样本',chapter:'测试章节',lesson:'普通页',knowledge:[],methods:[],difficulty:3,notes:'原笔记'});
   window.__questions={1:question(1),2:question(2)};
   window.__baskets={1:{id:1,name:'已保存的自定义试卷',question_ids:[2,1],settings:{default_score:8,answer_space:7,space_mode:'manual'},items:[{question_id:2,score:9,answer_space:7},{question_id:1,score:8,answer_space:7}]}};
   let callbackId=0;
   Object.defineProperty(globalThis,'localStorage',{value:{getItem:()=>JSON.stringify(selected),setItem:()=>{}},configurable:true});
   window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
   window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:'main'}},transformCallback:callback=>{window.__callbacks[++callbackId]=callback;return callbackId;},unregisterCallback:()=>{},invoke:async(command,args)=>{
    window.__calls.push({command,args});
    if(command==='plugin:event|listen'){window.__listeners[args.event]=window.__callbacks[args.handler];return 1;}
    if(command==='plugin:window|is_maximized')return false;
    if(command==='workspace_session')return 'test-session';
    if(command==='metadata_get')return {counts:{questions:2}};
    if(command==='questions_list')return {items:Object.values(window.__questions),total:2,page:1,page_size:16};
    if(command==='question_get')return window.__questions[args.id];
    if(command==='recommendations_list'||command==='tasks_list')return [];
    if(command==='unsaved_state'){
     window.__maxNativeInFlight=Math.max(window.__maxNativeInFlight,++window.__nativeInFlight);
     if(window.__deferNative)await new Promise(resolve=>window.__writes.push(resolve));
     window.__nativeDirty=args.dirty;window.__nativeInFlight--;return;
    }
    if(command==='app_state')return {dirty:window.__nativeDirty,busy:window.__busy};
    if(command==='app_exit'){if(window.__nativeDirty||window.__busy)throw{code:'exit_pending',message:'请先保存编辑并等待任务完成'};return;}
    if(command==='baskets_list')return Object.values(window.__baskets);
    if(command==='baskets_get')return window.__baskets[args.id];
    if(command==='baskets_create'||command==='baskets_update'){
     if(window.__deferSave)await new Promise(resolve=>window.__finishSave=resolve);
     if(window.__failSave)throw{code:'test_save_failure',message:'合成保存失败'};
     const id=args.id||2;return window.__baskets[id]={...args.patch,id,name:args.patch.name.trim()};
    }
    if(command==='question_update'){
     if(window.__failSave)throw{code:'test_save_failure',message:'合成保存失败'};
     const current=window.__questions[args.id];return window.__questions[args.id]={...current,...args.changes,revision:current.revision+1};
    }
    throw new Error('Unexpected command: '+command);
   }};
   window.__emit=(event,payload)=>window.__listeners[event]({event,id:1,payload});
  },selected);
  await page.setContent(`<style>${fs.readFileSync(path.resolve(__dirname,'../../frontend/src/styles.css'),'utf8')}</style><div id="root"></div>`);await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.waitForFunction(()=>window.__listeners['close-requested']);await page.getByRole('button',{name:'查看题目',exact:true}).first().waitFor();await dirty(page,false);return page;
 }
 try{
  const page=await open();const nav=name=>page.locator('nav').getByRole('button',{name,exact:true});
  await nav('组卷题篮').click();await page.getByLabel('试卷名称',{exact:true}).waitFor();await dirty(page,false);
  await page.getByLabel(/^文件格式/).selectOption('html');await page.getByRole('button',{name:'教师版',exact:true}).click();await nav('我的题库').click();await dirty(page,false);
  // Simulate a stale native flag left by the previous frontend: no confirmation is needed.
  await page.evaluate(()=>window.__nativeDirty=true);await close(page);await page.waitForFunction(()=>window.__calls.some(c=>c.command==='app_exit'));
  assert.equal(await page.getByRole('dialog',{name:'退出前保存与等待'}).count(),0);
  await nav('组卷题篮').click();
  await page.getByLabel(/^已存题篮/).selectOption('1');await page.waitForFunction(()=>document.querySelector('.basket-first-row input').value==='已保存的自定义试卷');await dirty(page,false);
  await page.getByLabel(/^已存题篮/).selectOption('');await page.waitForFunction(()=>document.querySelector('.basket-first-row input').value==='数学课堂练习');await dirty(page,false);
  assert.equal(await page.getByRole('spinbutton',{name:'大题基础空行',exact:true}).inputValue(),'3');
  await page.getByRole('button',{name:'组卷设置',exact:true}).click();assert.equal(await page.getByLabel('默认分值',{exact:true}).inputValue(),'5');assert.equal(await page.getByLabel(/^答题空间/).inputValue(),'auto');
  // Actual mutations become dirty; restoring the original values returns to clean.
  await page.getByLabel('试卷名称',{exact:true}).fill('更改名称');await dirty(page,true);await page.getByLabel('试卷名称',{exact:true}).fill('数学课堂练习');await dirty(page,false);
  await page.getByRole('spinbutton',{name:'第1题分值',exact:true}).fill('7');await dirty(page,true);await page.getByRole('spinbutton',{name:'第1题分值',exact:true}).fill('5');await dirty(page,false);
  await page.getByRole('spinbutton',{name:'大题基础空行',exact:true}).fill('6');await dirty(page,true);await page.getByRole('spinbutton',{name:'大题基础空行',exact:true}).fill('3');await dirty(page,false);
  await page.getByRole('button',{name:'下移',exact:true}).first().click();await dirty(page,true);await page.getByRole('button',{name:'上移',exact:true}).nth(1).click();await dirty(page,false);
  // Adopt the server's normalized saved baseline, including trimmed names.
  await page.getByLabel('试卷名称',{exact:true}).fill('  规范化试卷  ');await page.getByRole('button',{name:'保存题篮',exact:true}).click();await page.waitForFunction(()=>document.querySelector('.basket-first-row input').value==='规范化试卷');await dirty(page,false);
  // Saving the submitted version cannot overwrite or mark subsequent edits clean.
  await page.getByLabel('试卷名称',{exact:true}).fill('提交版本');await page.evaluate(()=>{window.__deferSave=true;window.__saveAll().then(result=>window.__saveResult=result);});await page.waitForFunction(()=>!!window.__finishSave);
  await page.getByLabel('试卷名称',{exact:true}).fill('保存期间的新编辑');await page.evaluate(()=>{window.__deferSave=false;window.__finishSave();});await page.waitForFunction(()=>window.__saveResult!==undefined);assert.equal(await page.evaluate(()=>window.__saveResult),false);assert.equal(await page.getByLabel('试卷名称',{exact:true}).inputValue(),'保存期间的新编辑');await dirty(page,true);
  const priorExits=await exits(page);await close(page);await page.getByRole('button',{name:'保存并退出',exact:true}).waitFor();assert.equal(await exits(page),priorExits);await page.screenshot({path:path.join(__dirname,'real-edit-confirm.png'),fullPage:true});
  await page.evaluate(()=>window.__failSave=true);await page.getByRole('button',{name:'保存并退出',exact:true}).click();await page.getByText('合成保存失败',{exact:true}).waitFor();assert.equal(await exits(page),priorExits);await dirty(page,true);
  await page.evaluate(()=>window.__failSave=false);await page.getByRole('button',{name:'保存并退出',exact:true}).click();await page.waitForFunction(count=>window.__calls.filter(c=>c.command==='app_exit').length>count,priorExits);await dirty(page,false);

  const editor=await open([]);await editor.getByRole('button',{name:'查看题目',exact:true}).first().click();await editor.getByRole('dialog',{name:'题目详情',exact:true}).waitFor();await dirty(editor,false);
  for(const name of ['内容与分类','答案与 LaTeX','教学笔记','题目预览'])await editor.getByRole('button',{name,exact:true}).click();await dirty(editor,false);await editor.getByRole('button',{name:'关闭',exact:true}).last().click();await dirty(editor,false);
  await editor.screenshot({path:path.join(__dirname,'browse-clean.png'),fullPage:true});
  await editor.getByRole('button',{name:'查看题目',exact:true}).first().click();await editor.getByRole('button',{name:'教学笔记',exact:true}).click();const notes=editor.getByPlaceholder('例如：先引导学生寻找等量关系，再讨论两种解法…');await notes.fill('实际编辑的笔记');await dirty(editor,true);
  await close(editor);await editor.getByRole('button',{name:'取消退出',exact:true}).click();assert.equal(await exits(editor),0);assert.equal(await notes.inputValue(),'实际编辑的笔记');await editor.getByRole('button',{name:'保存修改',exact:true}).click();await dirty(editor,false);
  assert.equal(await editor.evaluate(()=>window.__questions[1].notes),'实际编辑的笔记');assert.equal(await editor.evaluate(()=>window.__questions[1].stem_html),'<p>独立合成题 1：计算并说明理由。</p>');

  const queue=await open([1]);await queue.locator('nav').getByRole('button',{name:'组卷题篮',exact:true}).click();await dirty(queue,false);await queue.evaluate(()=>window.__deferNative=true);
  await queue.getByLabel('试卷名称',{exact:true}).fill('编辑后还原');await queue.waitForFunction(()=>window.__writes.length===1);await queue.getByLabel('试卷名称',{exact:true}).fill('数学课堂练习');await settle(queue);assert.equal(await queue.evaluate(()=>window.__isDirty()),false);
  await close(queue);assert.equal(await exits(queue),0);assert.equal(await queue.getByRole('dialog',{name:'退出前保存与等待'}).count(),0);
  await queue.evaluate(()=>{window.__deferNative=false;window.__writes[0]();});await queue.waitForFunction(()=>window.__calls.some(c=>c.command==='app_exit'));await dirty(queue,false);assert.equal(await queue.evaluate(()=>window.__maxNativeInFlight),1,'Native dirty writes must be ordered');
  // Cancelling a wait invalidates the async exit even when the task finishes later.
  const wait=await open([]);await wait.evaluate(()=>{window.__busy=true;window.__emit('close-requested');});await wait.getByRole('button',{name:'等待完成后退出',exact:true}).click();await wait.getByRole('status').waitFor();await wait.getByRole('button',{name:'取消退出',exact:true}).click();await wait.evaluate(()=>window.__busy=false);await wait.waitForTimeout(500);assert.equal(await exits(wait),0);
  assert.deepEqual(errors,[]);fs.writeFileSync(path.join(__dirname,'ui-proof.json'),JSON.stringify({restored_selection_is_clean:true,browse_and_export_options_are_clean:true,custom_basket_then_new_resets_settings:true,reverting_edits_is_clean:true,normalized_save_is_clean:true,new_edits_during_save_preserved:true,real_edits_and_failed_saves_block_exit:true,editor_browse_and_save_verified:true,stale_native_state_exits_without_prompt:true,native_dirty_writes_serialized:true,cancelled_wait_does_not_exit:true,actual_user_data_touched:false,errors},null,2));
  console.log('PASS restored basket, browse, actual edits, save/revert, concurrent edits, stale native state, ordered writes and cancelled exit');
 }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
