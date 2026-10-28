const assert=require('node:assert/strict');
const path=require('node:path');const fs=require('node:fs');
const {createRequire}=require('node:module');
const {build}=createRequire(path.resolve(__dirname,'../../frontend/package.json'))('esbuild');
const {chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const uuid=n=>n.toString(16).padStart(32,'0');
const task=(n,status='running',extra={})=>({id:n,task_id:uuid(n),kind:'export',request:{source:{kind:'catalog',question_ids:[1]},format:'pdf'},status,stage:'排版中',progress:40,can_cancel:status==='running'||status==='queued',...extra});
const output=(n,saved_path=`D:/results/${n}.pdf`)=>({output_id:uuid(n+100),filename:path.win32.basename(saved_path),saved_path,bytes:100,questions:1});

(async()=>{
 const bundle=await build({stdin:{contents:`import React,{useCallback,useState}from'react';import{createRoot}from'react-dom/client';import DesktopTasks from'./src/DesktopTasks';import{useUnsavedChanges}from'./src/unsavedChanges';function Fixture(){const[dirty,setDirty]=useState(false);window.__setDirty=setDirty;useUnsavedChanges('qa-edit',dirty,async()=>{window.__saves++;if(!window.__saveReturns)return false;setDirty(false);return true;});const toast=useCallback((text,error)=>window.__toasts.push({text,error}),[]);const navigate=useCallback(view=>window.__navs.push(view),[]);return React.createElement(DesktopTasks,{toast,navigate});}createRoot(document.getElementById('root')).render(React.createElement(Fixture));`,resolveDir:path.resolve(__dirname,'../../frontend')},bundle:true,write:false,format:'iife',jsx:'automatic',define:{'process.env.NODE_ENV':'"production"'}});
 const browser=await chromium.launch({channel:'msedge',headless:true});const errors=[];
 async function open(defer=false,records=[]){
  const page=await browser.newPage({viewport:{width:1440,height:1000}});page.setDefaultTimeout(5000);page.on('pageerror',e=>errors.push(e.message));
  await page.goto('about:blank');
  await page.evaluate(({defer,records})=>{
   globalThis.isTauri=true;window.__calls=[];window.__callbacks={};window.__listeners={};window.__reads=[];window.__records=records;window.__defer=defer;window.__busy=false;window.__saves=0;window.__saveReturns=true;window.__toasts=[];window.__navs=[];
   window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
   let callbackId=0;
   window.__TAURI_INTERNALS__={transformCallback:callback=>{window.__callbacks[++callbackId]=callback;return callbackId;},unregisterCallback:()=>{},invoke:async(command,args)=>{
    window.__calls.push({command,args});
    if(command==='plugin:event|listen'){window.__listeners[args.event]=window.__callbacks[args.handler];return 1;}
    if(command==='tasks_list'){if(window.__defer)return new Promise(resolve=>window.__reads.push(resolve));return window.__records;}
    if(command==='app_state')return {busy:window.__busy,dirty:false};
    return null;
   }};
   window.__emit=(event,payload)=>window.__listeners[event]({event,id:1,payload});
  },{defer,records});
  await page.setContent(`<style>${fs.readFileSync(path.resolve(__dirname,'../../frontend/src/styles.css'),'utf8')}</style><div id="root"></div>`);
  await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.waitForFunction(()=>window.__listeners['task-progress']&&window.__listeners['close-requested']);
  return page;
 }
 const settle=page=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
 const emit=(page,record)=>page.evaluate(record=>window.__emit('task-progress',record),record);
 const saved=(page,result)=>page.evaluate(detail=>window.dispatchEvent(new CustomEvent('math-export-saved',{detail})),result);
 try{
  const page=await open(true);const historical=Array.from({length:105},(_,i)=>task(1000+i,'succeeded'));
  await emit(page,task(1,'queued'));await emit(page,task(1,'running',{progress:80}));
  await emit(page,task(1,'succeeded'));
  await page.evaluate(records=>window.__reads[0](records),[task(1,'queued'),task(2000,'failed'),...historical]);await settle(page);
  assert.equal(await page.locator('.desktop-task-toggle').count(),0,'Old bootstrap records must not bring completed tasks back');
  const b=task(2),c=task(3,'failed',{request:{source:{kind:'catalog',question_ids:[1]},format:'docx'},error:{message:'磁盘空间不足'}}),d=task(4,'running',{kind:'restore_apply',request:{},stage:'正在完成保存',can_cancel:false});
  await emit(page,b);await emit(page,c);await emit(page,d);
  for(let n=1;n<=4;n++)await saved(page,output(n));
  await saved(page,output(5,'d:\\RESULTS\\4.pdf'));await settle(page);
  assert.equal(await page.locator('.desktop-task-output').count(),3);
  assert.deepEqual(await page.locator('.desktop-task-output-name>b').allTextContents(),['4.pdf','3.pdf','2.pdf']);
  assert.equal(await page.getByText('已完成·已完成',{exact:false}).count(),0);
  const types=await page.locator('.desktop-task-panel>.desktop-task').evaluateAll(nodes=>nodes.map(n=>n.classList.contains('desktop-task-output')?'output':n.querySelector('.desktop-task-status').textContent));
  assert.deepEqual(types,['运行中','运行中','失败','output','output','output']);
  const collapse=await page.getByRole('button',{name:'收起',exact:true}).boundingBox();const openBox=await page.getByRole('button',{name:'打开成果',exact:true}).first().boundingBox();
  assert.ok(openBox.y>=collapse.y+collapse.height&&Math.abs(openBox.x+openBox.width-collapse.x-collapse.width)<2);
  await page.getByRole('button',{name:'打开成果',exact:true}).first().click();
  assert.equal(await page.evaluate(()=>window.__calls.find(c=>c.command==='export_open').args.outputId),uuid(105));
  await page.locator(`[data-task-id="${c.task_id}"]`).getByRole('button',{name:'重新执行',exact:true}).click();
  await page.waitForFunction(()=>window.__calls.some(c=>c.command==='export_start'));
  assert.equal(await page.evaluate(()=>window.__calls.find(c=>c.command==='export_start').args.request.format),'docx');
  // A close refresh races live progress, then two close reads return in reverse order.
  await page.evaluate(()=>{window.__busy=true;window.__emit('close-requested');});await page.waitForFunction(()=>window.__reads.length===2);
  await emit(page,{...b,progress:90});await page.evaluate(records=>window.__reads[1](records),[task(2,'queued',{progress:0}),d]);await settle(page);
  assert.equal(await page.locator(`[data-task-id="${b.task_id}"] progress`).getAttribute('value'),'90');
  await page.getByRole('button',{name:'取消退出',exact:true}).click();
  await page.evaluate(()=>{window.__emit('close-requested');window.__emit('close-requested');});await page.waitForFunction(()=>window.__reads.length===4);
  await page.evaluate(records=>window.__reads[3](records),[{...b,progress:95},d]);await settle(page);
  await page.evaluate(records=>window.__reads[2](records),[{...b,progress:1},d]);await settle(page);
  assert.equal(await page.locator(`[data-task-id="${b.task_id}"] progress`).getAttribute('value'),'95');
  await page.getByRole('button',{name:'取消退出',exact:true}).click();
  await page.screenshot({path:path.join(__dirname,'task-panel.png'),fullPage:true});
  await page.locator(`[data-task-id="${c.task_id}"]`).getByRole('button',{name:/关闭失败任务/}).click();await emit(page,c);await settle(page);
  assert.equal(await page.locator(`[data-task-id="${c.task_id}"]`).count(),0);
  await page.locator('.desktop-task-output').first().getByRole('button',{name:/移除成果/}).click();assert.equal(await page.locator('.desktop-task-output').count(),2);
  await page.locator(`[data-task-id="${b.task_id}"]`).getByRole('button',{name:'取消任务',exact:true}).click();
  assert.deepEqual(await page.evaluate(()=>window.__calls.filter(c=>c.command==='task_cancel').map(c=>c.args.id)),[b.task_id]);
  await page.getByRole('button',{name:'清空已结束',exact:true}).click();await settle(page);
  assert.equal(await page.locator('.desktop-task-output').count(),0);assert.equal(await page.locator('[data-task-id]').count(),2);
  await emit(page,task(2,'cancelled'));await emit(page,b);await settle(page);assert.equal(await page.locator('[data-task-id]').count(),1);
  await page.evaluate(record=>{window.__defer=false;window.__records=[record];window.__busy=true;window.__emit('close-requested');},d);
  await page.getByRole('dialog',{name:'退出前保存与等待'}).waitFor();assert.equal(await page.getByRole('button',{name:'取消任务并退出',exact:true}).count(),0);
  await page.getByRole('button',{name:'等待完成后退出',exact:true}).click();await page.getByRole('status').waitFor();
  assert.equal(await page.evaluate(()=>window.__calls.filter(c=>c.command==='app_exit').length),0);
  await emit(page,{...d,status:'succeeded'});await page.evaluate(()=>window.__busy=false);await page.waitForFunction(()=>window.__calls.some(c=>c.command==='app_exit'));
  assert.equal(await page.locator('.desktop-task-toggle').count(),0);
  const restarted=await open(false,[...historical,c]);await settle(restarted);
  assert.equal(await restarted.locator('.desktop-task-toggle').count(),0);assert.equal(await restarted.locator('.desktop-task-output').count(),0);
  await restarted.screenshot({path:path.join(__dirname,'empty-panel.png'),fullPage:true});
  await restarted.evaluate(()=>{window.__setDirty(true);window.__saveReturns=false;});await settle(restarted);await restarted.evaluate(()=>window.__emit('close-requested'));
  await restarted.getByRole('button',{name:'保存并退出',exact:true}).click();await settle(restarted);
  assert.equal(await restarted.evaluate(()=>window.__saves),1);assert.equal(await restarted.evaluate(()=>window.__calls.filter(c=>c.command==='app_exit').length),0);
  await restarted.evaluate(()=>window.__saveReturns=true);await restarted.getByRole('button',{name:'保存并退出',exact:true}).click();await restarted.waitForFunction(()=>window.__calls.some(c=>c.command==='app_exit'));
  assert.equal(await restarted.evaluate(()=>window.__saves),2);assert.deepEqual(errors,[]);
  fs.writeFileSync(path.join(__dirname,'ui-proof.json'),JSON.stringify({historical_records_hidden:106,latest_outputs:3,windows_path_dedup:true,stale_snapshots_and_reverse_responses_checked:true,failed_retry_and_dismiss:true,clear_preserves_running:true,critical_save_waits_before_exit:true,dirty_save_failure_blocks_exit:true,restart_has_no_history_or_outputs:true,errors},null,2));
  console.log('PASS task lifecycle, output retention, pending reads, failure handling, clear, restart and exit protection');
 }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
