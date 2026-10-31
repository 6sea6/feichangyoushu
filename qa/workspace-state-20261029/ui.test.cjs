// Real React components and IPC adapter. Synthetic in-memory records only.
const assert=require('node:assert/strict');
const fs=require('node:fs');const path=require('node:path');const os=require('node:os');const {createRequire}=require('node:module');
const root=path.resolve(__dirname,'../..');
const {build}=createRequire(path.join(root,'frontend/package.json'))('esbuild');
const runtime=process.env.PLAYWRIGHT_NODE_MODULES||path.join(os.homedir(),'.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules');
const {chromium}=require(path.join(runtime,'playwright'));

(async()=>{
 const bundle=await build({stdin:{contents:`import React,{useState}from'react';import{createRoot}from'react-dom/client';import App,{QuestionEditor}from'./src/App';import{api}from'./src/service';import{hasUnsavedChanges,saveUnsavedChanges,synchronizeUnsavedState}from'./src/unsavedChanges';window.__api=api;window.__isDirty=hasUnsavedChanges;window.__saveAll=saveUnsavedChanges;window.__sync=synchronizeUnsavedState;const appRoot=createRoot(document.getElementById('root'));appRoot.render(<App/>);function Creator(){const[q,setQ]=useState({id:0,revision:1,stem_html:'<p>新题正文</p>',group:'',chapter:'',lesson:'',knowledge:[],methods:[],difficulty:3,notes:''});return <QuestionEditor question={q} selected={[]} onAdd={()=>{}} onClose={()=>{}} onSaved={setQ} toast={()=>{}} onOpen={()=>{}} onMistakesChanged={()=>{}}/>;}window.__mountCreator=()=>appRoot.render(<Creator/>);`,resolveDir:path.join(root,'frontend'),loader:'tsx'},bundle:true,write:false,format:'iife',jsx:'automatic',define:{'process.env.NODE_ENV':'"production"'}});
 const browser=await chromium.launch({channel:'msedge',headless:true});const errors=[];const results=[];
 const nav=(p,name)=>p.locator('nav').getByRole('button',{name,exact:true});
 const notes=p=>p.getByPlaceholder('例如：先引导学生寻找等量关系，再讨论两种解法…');
 const dirty=async(p,value)=>{await p.waitForFunction(value=>window.__isDirty()===value,value);await p.evaluate(()=>window.__sync());assert.equal(await p.evaluate(()=>window.__nativeDirty),value);};
 const decide=(p,name)=>p.getByRole('dialog',{name:'处理未保存修改',exact:true}).getByRole('button',{name,exact:true}).click();
 async function open(selected=[]){
  const p=await browser.newPage({viewport:{width:1440,height:1100}});p.setDefaultTimeout(6000);p.on('pageerror',e=>errors.push(e.message));
  await p.route('http://math-assets.localhost/**',route=>route.fulfill({contentType:'image/svg+xml',body:'<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="20" height="20" fill="green"/></svg>'}));
  await p.goto('about:blank');await p.evaluate(selected=>{
   globalThis.isTauri=true;window.__calls=[];window.__callbacks={};window.__listeners={};window.__nativeDirty=false;window.__session='session-one';window.__fail=false;window.__mistakes=[];window.__storageThrows=false;window.__selection=JSON.stringify(selected);
   const question=id=>({id,revision:1,stem_html:`<p>合成题 ${id}</p>`,group:'回归',chapter:'合成章',lesson:'合成课',knowledge:[],methods:[],difficulty:3,notes:'原笔记',source_pages:[{id:'source',html:'<p>来源原稿页面</p><img src="/assets/'+ 'a'.repeat(64)+'.svg">'}]});
   window.__questions={1:question(1),2:question(2)};window.__baskets={1:{id:1,name:'已存试卷',question_ids:[2,1],settings:{default_score:8,answer_space:7},items:[{question_id:2,score:9,answer_space:7},{question_id:1,score:8,answer_space:7}]}};
   Object.defineProperty(globalThis,'localStorage',{value:{getItem:()=>window.__selection,setItem:(key,value)=>{if(window.__storageThrows)throw new Error('storage unavailable');window.__selection=value;}},configurable:true});
   let callbackId=0;window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
   window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:'main'}},transformCallback:callback=>{window.__callbacks[++callbackId]=callback;return callbackId;},unregisterCallback:()=>{},invoke:async(command,args)=>{
    window.__calls.push({command,args});
    if(command==='plugin:event|listen'){window.__listeners[args.event]=window.__callbacks[args.handler];return 1;}
    if(command==='plugin:event|unlisten')return;
    if(command==='plugin:window|is_maximized')return false;
    if(command==='workspace_session')return window.__session;
    if(args?.workspaceSession&&args.workspaceSession!==window.__session)throw{code:'workspace_session_changed',message:'旧会话被拒绝'};
    if(command==='unsaved_state'){window.__nativeDirty=args.dirty;return;}
    if(command==='app_state')return{dirty:window.__nativeDirty,busy:false};
    if(command==='app_exit'){if(window.__nativeDirty)throw{code:'exit_pending',message:'尚有草稿'};return;}
    if(command==='tasks_list')return[];
    if(command==='metadata_get')return{counts:{questions:Object.keys(window.__questions).length,mistakes:window.__mistakes.length}};
    if(command==='questions_list')return{items:Object.values(window.__questions),total:Object.keys(window.__questions).length,page:1,page_size:16};
    if(command==='question_get'){if(!window.__questions[args.id])throw{code:'not_found',message:'题目不存在'};return structuredClone(window.__questions[args.id]);}
    if(command==='recommendations_list')return{items:[window.__questions[2]]};
    if(command==='question_update'||command==='question_create'){
     if(window.__fail)throw{code:'test_failure',message:'合成保存失败'};
     const id=args.id||3;const base=window.__questions[id]||{id,revision:0};if(args.expectedRevision&&args.expectedRevision!==base.revision)throw{code:'version_conflict',message:'版本冲突'};
     return structuredClone(window.__questions[id]={...base,...args.changes,id,revision:base.revision+1});
    }
    if(command==='question_delete'){delete window.__questions[args.id];return{ok:true};}
    if(command==='baskets_list')return Object.values(window.__baskets);
    if(command==='baskets_get')return structuredClone(window.__baskets[args.id]);
    if(command==='baskets_update'||command==='baskets_create'){
     if(window.__fail)throw{code:'test_failure',message:'合成保存失败'};const id=args.id||2;return structuredClone(window.__baskets[id]={...args.patch,id,name:args.patch.name.trim()});
    }
    if(command==='mistakes_list')return structuredClone(window.__mistakes.map(m=>({...m,question:window.__questions[m.question_id]})));
    if(command==='mistakes_update'){
     if(window.__fail)throw{code:'test_failure',message:'合成笔记保存失败'};const m=window.__mistakes.find(m=>m.id===args.id);Object.assign(m,args.patch);return structuredClone(m);
    }
    if(command==='mistakes_delete'){window.__mistakes=window.__mistakes.filter(m=>m.id!==args.id);return{ok:true};}
    if(command==='content_apply'||command==='package_apply'){window.__questions[1]={...window.__questions[1],stem_html:'<p>'+command+' 后的新题干</p>',revision:window.__questions[1].revision+1};return{updated:1,new:0,kept_local:0};}
    if(command==='backup_restore_preview')return{preview_id:'b'.repeat(32),filename:'synthetic.zip',counts:{questions:1,baskets:1},warnings:[]};
    if(command==='backup_restore_apply'){
     window.__session='session-two';window.__questions={1:{...question(1),stem_html:'<p>恢复后的题干</p>'}};window.__baskets={1:{id:1,name:'恢复后的同号试卷',question_ids:[1],settings:{default_score:1,answer_space:1},items:[{question_id:1,score:1,answer_space:1}]}};return{ok:true,workspace_session:window.__session,cache_cleanup_pending:true};
    }
    if(command.endsWith('_cancel'))return;
    throw new Error('Unexpected command: '+command);
   }};
   window.__emit=(event,payload)=>window.__listeners[event]({event,id:1,payload});
  },selected);
  await p.setContent(`<style>${fs.readFileSync(path.join(root,'frontend/src/styles.css'),'utf8')}</style><div id="root"></div>`);await p.addScriptTag({content:bundle.outputFiles[0].text});await p.getByRole('button',{name:'查看题目',exact:true}).first().waitFor();await dirty(p,false);return p;
 }
 async function test(name,run){if(process.env.STATE_CASE&&!name.includes(process.env.STATE_CASE))return;try{await run();results.push({name,passed:true});console.log('PASS '+name);}catch(e){results.push({name,passed:false,error:String(e.stack||e)});throw e;}}
 try{
  await test('question submission advances revision while later input and retry remain dirty; exit joins the same save',async()=>{
   const p=await open();await p.getByRole('button',{name:'查看题目',exact:true}).first().click();await p.getByRole('button',{name:'教学笔记',exact:true}).click();
   await p.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='question_update'&&!window.__released)await new Promise(r=>window.__finish=r);return invoke(c,a);};});
   await notes(p).fill('提交 A');await p.getByRole('button',{name:'保存修改',exact:true}).click();await p.waitForFunction(()=>!!window.__finish);await notes(p).fill('之后 B');
   await p.evaluate(()=>{void window.__saveAll().then(value=>window.__saved=value);});await p.evaluate(()=>{window.__released=true;window.__finish();});await p.waitForFunction(()=>window.__saved!==undefined);
   assert.equal(await p.evaluate(()=>window.__saved),false);assert.equal(await notes(p).inputValue(),'之后 B');await dirty(p,true);assert.equal(await p.evaluate(()=>window.__calls.filter(c=>c.command==='question_update').length),1);
   await p.evaluate(()=>window.__fail=true);await p.getByRole('button',{name:'保存修改',exact:true}).click();await p.getByText('合成保存失败',{exact:true}).waitFor();await dirty(p,true);
   await p.evaluate(()=>window.__fail=false);await p.getByRole('button',{name:'保存修改',exact:true}).click();await dirty(p,false);assert.equal(await p.evaluate(()=>window.__questions[1].notes),'之后 B');assert.equal(await p.evaluate(()=>window.__questions[1].revision),3);await p.close();
  });
  await test('new question id acknowledgement preserves input typed during creation and retries as update',async()=>{
   const p=await open();await p.evaluate(()=>{window.__mountCreator();const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='question_create')await new Promise(r=>window.__finish=r);return invoke(c,a);};});
   await p.getByRole('button',{name:'教学笔记',exact:true}).click();await notes(p).fill('新题提交 A');await p.getByRole('button',{name:'保存修改',exact:true}).click();await p.waitForFunction(()=>!!window.__finish);await notes(p).fill('新题后续 B');await p.evaluate(()=>window.__finish());await p.getByText('QUESTION 0003',{exact:true}).waitFor();assert.equal(await notes(p).inputValue(),'新题后续 B');await dirty(p,true);
   await p.getByRole('button',{name:'保存修改',exact:true}).click();await dirty(p,false);assert.equal(await p.evaluate(()=>window.__questions[3].notes),'新题后续 B');assert.equal(await p.evaluate(()=>window.__calls.filter(c=>c.command==='question_create').length),1);await p.close();
  });
  await test('recommendation switches handle cancel, failed save and explicit discard',async()=>{
   const p=await open();await p.getByRole('button',{name:'查看题目',exact:true}).first().click();await p.getByRole('button',{name:'教学笔记',exact:true}).click();await notes(p).fill('重要草稿');await p.locator('.recommendation').click();await decide(p,'取消切换');assert.equal(await notes(p).inputValue(),'重要草稿');
   await p.evaluate(()=>window.__fail=true);await p.locator('.recommendation').click();await decide(p,'保存并继续');await p.getByText('合成保存失败',{exact:true}).waitFor();assert.equal(await notes(p).inputValue(),'重要草稿');await dirty(p,true);
   await p.locator('.recommendation').click();await decide(p,'放弃修改并继续');await p.getByText('QUESTION 0002',{exact:true}).waitFor();await dirty(p,false);assert.equal(await p.evaluate(()=>window.__questions[1].notes),'原笔记');await p.close();
  });
  await test('late question reads cannot discard input or overwrite a newer opened object',async()=>{
   const p=await open();await p.getByRole('button',{name:'查看题目',exact:true}).first().click();await p.getByRole('button',{name:'教学笔记',exact:true}).click();
   await p.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='question_get'&&a.id===2)await new Promise(r=>window.__finish=r);return invoke(c,a);};});
   await p.locator('.recommendation').click();await p.waitForFunction(()=>!!window.__finish);await notes(p).fill('读取期间的新输入');await p.evaluate(()=>window.__finish());await decide(p,'取消切换');assert.equal(await notes(p).inputValue(),'读取期间的新输入');await p.close();
   const q=await open();await q.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='question_get'&&a.id===1)await new Promise(r=>window.__finish=r);return invoke(c,a);};});
   await q.getByRole('button',{name:'查看题目',exact:true}).nth(0).click();await q.waitForFunction(()=>!!window.__finish);await q.getByRole('button',{name:'查看题目',exact:true}).nth(1).click();await q.getByText('QUESTION 0002',{exact:true}).waitFor();await q.evaluate(()=>window.__finish());await q.waitForTimeout(60);assert.equal(await q.getByText('QUESTION 0002',{exact:true}).count(),1);await q.close();
  });
  await test('basket replacement handles drafts, pending saves and input made while the target loads',async()=>{
   const p=await open([1]);await nav(p,'组卷题篮').click();const name=p.getByLabel('试卷名称',{exact:true});await name.fill('未保存试卷');await p.getByLabel(/^已存题篮/).selectOption('1');await decide(p,'取消切换');assert.equal(await name.inputValue(),'未保存试卷');
   await p.getByLabel(/^已存题篮/).selectOption('1');await decide(p,'保存并继续');await p.waitForFunction(()=>document.querySelector('.basket-first-row input').value==='已存试卷');await dirty(p,false);
   await p.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='baskets_get'&&a.id===2)await new Promise(r=>window.__finishPick=r);return invoke(c,a);};});
   await p.getByLabel(/^已存题篮/).selectOption('2');await p.waitForFunction(()=>!!window.__finishPick);await name.fill('读取期间继续改题篮');await p.evaluate(()=>window.__finishPick());await decide(p,'取消切换');assert.equal(await name.inputValue(),'读取期间继续改题篮');await dirty(p,true);
   await nav(p,'错题本').click();await p.evaluate(()=>{window.__mistakes=[{id:1,question_id:1,notes:'错题',status:'待复习'}];});await p.getByRole('button',{name:'刷新',exact:true}).click();await p.getByRole('button',{name:'错题组卷',exact:true}).click();await decide(p,'取消切换');assert.equal(await nav(p,'错题本').getAttribute('class'),'nav-item active');await nav(p,'组卷题篮').click();assert.equal(await name.inputValue(),'读取期间继续改题篮');await p.close();
  });
  await test('restore rebuilds the session even with unavailable storage and cleanup warnings; old reads cannot repopulate',async()=>{
   const p=await open([1,2]);await nav(p,'组卷题篮').click();await p.getByLabel(/^已存题篮/).selectOption('1');await p.waitForFunction(()=>document.querySelector('.basket-first-row input').value==='已存试卷');
   await nav(p,'设置与备份').click();await p.evaluate(()=>window.__storageThrows=true);await p.getByRole('button',{name:'选择备份并预览',exact:true}).click();await p.getByRole('button',{name:'确认恢复',exact:true}).click();await p.getByText('备份恢复完成',{exact:true}).waitFor();
   await nav(p,'组卷题篮').click();assert.equal(await p.getByLabel('试卷名称',{exact:true}).inputValue(),'数学课堂练习');await p.getByText('题篮还是空的',{exact:true}).waitFor();assert.equal(await p.evaluate(()=>window.__baskets[1].name),'恢复后的同号试卷');
   await p.getByLabel(/^已存题篮/).selectOption('1');await p.waitForFunction(()=>document.querySelector('.basket-first-row input').value==='恢复后的同号试卷');await p.getByRole('button',{name:'保存题篮',exact:true}).click();await p.getByText('题篮已保存',{exact:true}).waitFor();assert.deepEqual(await p.evaluate(()=>window.__baskets[1].question_ids),[1]);assert.equal(await p.evaluate(()=>window.__calls.filter(c=>c.command==='baskets_update').at(-1).args.workspaceSession),'session-two');await p.close();
   const q=await open([1]);await q.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='question_get'&&a.id===1&&!window.__released){const saved=structuredClone(window.__questions[1]);await new Promise(r=>window.__finish=r);return saved;}return invoke(c,a);};});
   await nav(q,'组卷题篮').click();await q.waitForFunction(()=>!!window.__finish);await nav(q,'设置与备份').click();await q.getByRole('button',{name:'选择备份并预览',exact:true}).click();await q.getByRole('button',{name:'确认恢复',exact:true}).click();await q.getByText('备份恢复完成',{exact:true}).waitFor();await q.evaluate(()=>{window.__released=true;window.__finish();});await nav(q,'组卷题篮').click();await q.getByText('题篮还是空的',{exact:true}).waitFor();assert.equal(await q.locator('.basket-question-preview').count(),0);await q.close();
  });
  await test('restore resolves unsaved drafts before creating the restore preview',async()=>{
   const p=await open([1]);await nav(p,'组卷题篮').click();await p.getByLabel('试卷名称',{exact:true}).fill('恢复前草稿');await nav(p,'设置与备份').click();await p.getByRole('button',{name:'选择备份并预览',exact:true}).click();await decide(p,'取消切换');assert.equal(await p.evaluate(()=>window.__calls.filter(c=>c.command==='backup_restore_preview').length),0);
   await p.getByRole('button',{name:'选择备份并预览',exact:true}).click();await decide(p,'保存并继续');await p.getByRole('button',{name:'确认恢复',exact:true}).waitFor();assert.equal(await p.evaluate(()=>window.__baskets[2].name),'恢复前草稿');await dirty(p,false);await p.close();
  });
  await test('mistake note failures retain drafts across leave, refresh, delete and exit; later input survives the save',async()=>{
   const p=await open();await p.evaluate(()=>window.__mistakes=[{id:1,question_id:1,notes:'原错题笔记',status:'待复习'}]);await nav(p,'错题本').click();await p.locator('.mistake-note-text').dblclick();const note=p.getByRole('textbox',{name:'错题笔记',exact:true});await note.fill('保存失败的草稿');await p.evaluate(()=>window.__fail=true);await note.press('Control+Enter');await p.getByText('保存失败：合成笔记保存失败',{exact:true}).waitFor();await dirty(p,true);
   await nav(p,'我的题库').click();await decide(p,'取消切换');assert.equal(await note.inputValue(),'保存失败的草稿');await p.getByRole('button',{name:'刷新',exact:true}).click();await decide(p,'取消切换');assert.equal(await note.inputValue(),'保存失败的草稿');await p.getByRole('button',{name:'删除错题1',exact:true}).click();await decide(p,'保存并继续');await p.getByText('保存失败：合成笔记保存失败',{exact:true}).waitFor();assert.equal(await p.evaluate(()=>window.__mistakes.length),1);await dirty(p,true);
   await p.evaluate(()=>window.__emit('close-requested'));await p.getByRole('button',{name:'取消退出',exact:true}).click();assert.equal(await note.inputValue(),'保存失败的草稿');
   await p.evaluate(()=>{window.__fail=false;const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='mistakes_update'&&!window.__released)await new Promise(r=>window.__finish=r);return invoke(c,a);};});await note.press('Control+Enter');await p.waitForFunction(()=>!!window.__finish);await note.fill('保存期间继续输入');await p.evaluate(()=>{void window.__saveAll().then(result=>window.__saved=result);});await p.evaluate(()=>{window.__released=true;window.__finish();});await p.waitForFunction(()=>window.__saved!==undefined);assert.equal(await p.evaluate(()=>window.__saved),false);assert.equal(await note.inputValue(),'保存期间继续输入');await dirty(p,true);
   await p.evaluate(()=>window.__fail=true);await nav(p,'我的题库').click();await p.getByRole('dialog',{name:'处理未保存修改',exact:true}).waitFor();await p.evaluate(()=>window.__fail=false);await decide(p,'保存并继续');await nav(p,'错题本').click();await p.getByText('保存期间继续输入',{exact:true}).waitFor();await dirty(p,false);assert.equal(await p.evaluate(()=>window.__mistakes[0].notes),'保存期间继续输入');await p.close();
  });
  await test('pending mistake refresh and deletion cannot accept drafts that their results would unmount',async()=>{
   const p=await open();await p.evaluate(()=>window.__mistakes=[{id:1,question_id:1,notes:'原笔记',status:'待复习'}]);await nav(p,'错题本').click();await p.locator('.mistake-note-text').waitFor();
   await p.evaluate(()=>{const invoke=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=async(c,a)=>{if(c==='mistakes_list'&&!window.__refreshReleased)await new Promise(r=>window.__finishRefresh=r);if(c==='mistakes_delete')await new Promise(r=>window.__finishDelete=r);return invoke(c,a);};});
   await p.getByRole('button',{name:'刷新',exact:true}).click();await p.waitForFunction(()=>!!window.__finishRefresh);await p.locator('.mistake-note-text').dblclick();assert.equal(await p.getByRole('textbox',{name:'错题笔记',exact:true}).count(),0);
   await p.evaluate(()=>{window.__refreshReleased=true;window.__finishRefresh();});await p.getByText('正在读取错题…',{exact:true}).waitFor({state:'hidden'});
   await p.getByRole('button',{name:'删除错题1',exact:true}).click();await p.waitForFunction(()=>!!window.__finishDelete);await p.locator('.mistake-note-text').dblclick();assert.equal(await p.getByRole('textbox',{name:'错题笔记',exact:true}).count(),0);await p.evaluate(()=>window.__finishDelete());await p.getByText('暂无错题',{exact:true}).waitFor();await dirty(p,false);await p.close();
  });
  await test('question edits, content apply and imports invalidate resident previews; source pages remain displayed without rewriting',async()=>{
   const p=await open([1]);await nav(p,'组卷题篮').click();await p.locator('.basket-question-preview iframe').waitFor();await p.getByRole('button',{name:'查看题目 1',exact:true}).click();await p.getByText('查看来源原稿',{exact:true}).click();const source=p.locator('iframe[title="来源原稿第1页"]');assert.ok((await source.getAttribute('srcdoc')).includes('http://math-assets.localhost/workspace/'));assert.ok(await p.evaluate(()=>window.__questions[1].source_pages[0].html.includes('/assets/')));
   await p.getByRole('button',{name:'内容与分类',exact:true}).click();await p.getByLabel(/^题干 HTML/).fill('<p>已保存的新题干</p>');await p.getByRole('button',{name:'保存修改',exact:true}).click();await dirty(p,false);await p.getByRole('button',{name:'关闭',exact:true}).last().click();await p.waitForFunction(()=>document.querySelector('.basket-question-preview iframe')?.srcdoc.includes('已保存的新题干'));
   for(const endpoint of ['content','packages']){await p.evaluate(endpoint=>window.__api('/'+endpoint+'/apply',{method:'POST',body:JSON.stringify({preview_id:'c'.repeat(32),use_incoming:[],reviewed_ids:[1]})}),endpoint);await p.waitForFunction(expected=>document.querySelector('.basket-question-preview iframe')?.srcdoc.includes(expected),endpoint==='content'?'content_apply':'package_apply');}
   await p.evaluate(()=>window.__api('/questions/1',{method:'DELETE'}));await p.getByText('题目不存在',{exact:true}).waitFor();assert.equal(await p.locator('.basket-question-preview').count(),0);await p.close();
  });
  await test('one failed item has a terminal independent status with retry/removal; successful items render',async()=>{
   const p=await open([1,999]);await nav(p,'组卷题篮').click();await p.getByText('题目不存在',{exact:true}).waitFor();await p.locator('.basket-question-preview').waitFor();assert.equal(await p.getByText('正在加载题干与题图…',{exact:true}).count(),0);
   await p.evaluate(()=>window.__questions[999]={...window.__questions[1],id:999,stem_html:'<p>重试恢复的题目</p>'});await p.getByRole('button',{name:'重试题目 999',exact:true}).click();await p.waitForFunction(()=>document.querySelectorAll('.basket-question-preview').length===2);
   await p.evaluate(()=>window.__api('/questions/999',{method:'DELETE'}));await p.getByRole('button',{name:'重试题目 999',exact:true}).waitFor();await p.getByRole('button',{name:'移除题目',exact:true}).nth(1).click();assert.equal(await p.locator('.basket-item').count(),1);assert.equal(await p.locator('.basket-question-preview').count(),1);await p.close();
  });
  await test('answer placeholder persists with drafts and format changes; snapshot controls are absent',async()=>{
   const p=await open([1]);await p.evaluate(()=>window.__questions[1].stem_html='<p>填<span class="blank" data-blank-width-mm="16" data-blank-width-em="3.5"></span>.</p>');await nav(p,'组卷题篮').click();await p.locator('details.basket-settings').evaluate(el=>el.open=true);
   assert.equal(await p.frameLocator('.basket-question-preview iframe').locator('.blank').evaluate(el=>el.style.minWidth),'3.5em');
   const marker=p.getByLabel('添加答题占位符 ▲',{exact:true});assert.equal(await marker.isChecked(),false);
   assert.equal(await p.getByRole('button',{name:'保存冻结快照',exact:true}).count(),0);assert.equal(await p.getByLabel('导出内容',{exact:true}).count(),0);
   await marker.check();await dirty(p,true);await p.getByRole('button',{name:'保存题篮',exact:true}).click();await p.waitForFunction(()=>window.__baskets[2]?.settings.answer_placeholder===true);await dirty(p,false);
   await p.getByLabel(/^文件格式/).selectOption('html');assert.equal(await marker.isDisabled(),true);assert.equal(await marker.isChecked(),true);
   await p.getByLabel(/^文件格式/).selectOption('docx');assert.equal(await marker.isDisabled(),false);
   await marker.uncheck();await p.getByLabel(/^已存题篮/).selectOption('1');await decide(p,'取消切换');assert.equal(await marker.isChecked(),false);await dirty(p,true);
   await marker.check();await dirty(p,false);await p.getByLabel(/^已存题篮/).selectOption('1');await p.waitForFunction(()=>document.querySelector('.basket-first-row input').value==='已存试卷');assert.equal(await marker.isChecked(),false);
   await p.getByLabel(/^已存题篮/).selectOption('2');await p.waitForFunction(()=>document.querySelector('.basket-first-row input').value!=='已存试卷');assert.equal(await marker.isChecked(),true);
   assert.equal(await p.evaluate(()=>window.__calls.some(c=>c.command.startsWith('snapshot_'))),false);
   await p.locator('details.basket-settings').screenshot({path:path.join(root,'qa/answer-placeholder-20261101/settings.png')});await p.close();
  });
  assert.deepEqual(errors,[]);
 }finally{
  fs.writeFileSync(path.join(__dirname,'ui-proof.json'),JSON.stringify({scope:'Real React App and native service adapter with synthetic isolated IPC; no real workspace',actual_user_data_touched:false,results,errors},null,2));await browser.close();
 }
})().catch(e=>{console.error(e);process.exitCode=1;});
