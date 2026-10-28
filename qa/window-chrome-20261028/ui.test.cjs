const assert=require('node:assert/strict');
const fs=require('node:fs');const path=require('node:path');const{createRequire}=require('node:module');
const{build}=createRequire(path.resolve(__dirname,'../../frontend/package.json'))('esbuild');
const{chromium}=require('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
(async()=>{
 const compile=contents=>build({stdin:{contents,resolveDir:path.resolve(__dirname,'../../frontend')},bundle:true,write:false,format:'iife',jsx:'automatic',define:{'process.env.NODE_ENV':'"production"'}});
 const bundle=await compile(`import React from'react';import{createRoot}from'react-dom/client';import App from'./src/App';import{hasUnsavedChanges,synchronizeUnsavedState}from'./src/unsavedChanges';window.__dirty=hasUnsavedChanges;window.__sync=synchronizeUnsavedState;createRoot(document.getElementById('root')).render(React.createElement(App));`);
 const browser=await chromium.launch({channel:'msedge',headless:true});const errors=[];const dimensions=[];
 const css=fs.readFileSync(path.resolve(__dirname,'../../frontend/src/styles.css'),'utf8');
 async function open(){
  const page=await browser.newPage({viewport:{width:1280,height:860}});page.setDefaultTimeout(6000);page.on('pageerror',e=>errors.push(e.message));
  await page.goto('about:blank');await page.evaluate(()=>{
   globalThis.isTauri=true;let id=0;window.__calls=[];window.__callbacks={};window.__listeners={};window.__maximized=false;window.__nativeDirty=false;
   Object.defineProperty(globalThis,'localStorage',{value:{getItem:()=>null,setItem:()=>{}},configurable:true});
   window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};
   window.__emit=(event,payload)=>window.__listeners[event]?.({event,id:1,payload});
   window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:'main'}},transformCallback:cb=>{window.__callbacks[++id]=cb;return id;},unregisterCallback:()=>{},invoke:async(command,args)=>{
    window.__calls.push({command,args});
    if(command==='plugin:event|listen'){window.__listeners[args.event]=window.__callbacks[args.handler];return id;}
    if(command==='plugin:event|unlisten')return;
    if(command==='plugin:window|is_maximized')return window.__maximized;
    if(command==='plugin:window|toggle_maximize'){window.__maximized=!window.__maximized;return;}
    if(command==='plugin:window|minimize'||command==='plugin:window|start_dragging')return;
    if(command==='plugin:window|close'){window.__emit('close-requested');return;}
    if(command==='unsaved_state'){
     if(window.__failSync)throw new Error('合成同步失败');
     if(window.__deferSync)await new Promise(resolve=>window.__releaseSync=resolve);
     window.__nativeDirty=args.dirty;return;
    }
    if(command==='app_state')return{dirty:window.__nativeDirty,busy:false};
    if(command==='app_exit')return;
    if(command==='metadata_get')return{counts:{questions:16},groups:['合成验收'],chapters:['布局检查']};
    if(command==='questions_list')return{items:Array.from({length:16},(_,i)=>({id:i+1,revision:1,stem_html:`<p>独立合成题 ${i+1}：计算并说明理由。</p>`,group:'合成验收',chapter:'布局检查',lesson:'普通页',knowledge:[],methods:[],difficulty:3})),total:16,page:1,page_size:16};
    if(['recommendations_list','tasks_list','baskets_list'].includes(command))return[];
    throw new Error('Unexpected command: '+command);
   }};
  });
  await page.setContent(`<style>${css}</style><div id="root"></div>`);await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.getByRole('button',{name:'查看题目',exact:true}).first().waitFor();await page.waitForFunction(()=>window.__listeners['close-requested']);await page.evaluate(()=>window.__sync());return page;
 }
 const count=(page,command)=>page.evaluate(command=>window.__calls.filter(c=>c.command===command).length,command);
 try{
  const page=await open();const bar=page.locator('.window-topbar');
  for(const size of [{width:960,height:640},{width:1280,height:860},{width:1920,height:1080}]){
   await page.setViewportSize(size);await page.evaluate(()=>scrollTo(0,0));
   const geometry=await bar.evaluate(bar=>{const b=bar.getBoundingClientRect();const buttons=[...bar.querySelectorAll('button')].map(button=>{const r=button.getBoundingClientRect(),s=getComputedStyle(button);return{x:r.x,right:r.right,width:r.width,height:r.height,borders:[s.borderLeftWidth,s.borderRightWidth],background:s.backgroundColor};});return{x:b.x,y:b.y,width:b.width,height:b.height,buttons,gap:getComputedStyle(bar.querySelector('.window-controls')).gap,overflow:document.documentElement.scrollWidth>innerWidth};});
   assert.equal(geometry.height,40);assert.equal(geometry.y,0);assert.equal(geometry.gap,'0px');assert.equal(geometry.overflow,false);
   for(let i=0;i<3;i++){assert.equal(geometry.buttons[i].width,46);assert.equal(geometry.buttons[i].height,40);assert.deepEqual(geometry.buttons[i].borders,['0px','0px']);if(i)assert.equal(geometry.buttons[i].x,geometry.buttons[i-1].right);}
   assert.equal(geometry.buttons[2].right,size.width);dimensions.push({size,...geometry});
   await page.screenshot({path:path.join(__dirname,`library-${size.width}.png`)});
  }
  assert.equal(await page.locator('.local-badge').count(),0);
  await page.evaluate(()=>scrollTo(0,600));assert.equal((await bar.boundingBox()).y,0);await page.evaluate(()=>scrollTo(0,0));
  await page.getByRole('button',{name:'折叠侧栏',exact:true}).click();assert.equal((await bar.boundingBox()).height,40);await page.getByRole('button',{name:'展开侧栏',exact:true}).click();
  await page.locator('nav').getByRole('button',{name:'组卷题篮',exact:true}).click();await page.locator('.window-breadcrumb strong').getByText('组卷题篮',{exact:true}).waitFor();
  await page.setViewportSize({width:1280,height:860});await page.screenshot({path:path.join(__dirname,'basket-1280.png')});
  await page.getByRole('button',{name:'最小化窗口',exact:true}).click();assert.equal(await count(page,'plugin:window|minimize'),1);assert.equal(await count(page,'plugin:window|start_dragging'),0);
  await page.getByRole('button',{name:'最大化窗口',exact:true}).click();await page.getByRole('button',{name:'还原窗口',exact:true}).waitFor();await page.getByRole('button',{name:'还原窗口',exact:true}).click();await page.getByRole('button',{name:'最大化窗口',exact:true}).waitFor();
  // The OS can change maximization through its own shortcuts or snap actions.
  await page.evaluate(()=>{window.__maximized=true;window.__emit('tauri://resize',{width:1920,height:1080});});await page.getByRole('button',{name:'还原窗口',exact:true}).waitFor();
  await bar.dispatchEvent('mousedown',{button:0,detail:1});assert.equal(await count(page,'plugin:window|start_dragging'),1);
  await bar.dispatchEvent('mousedown',{button:0,detail:2});await page.getByRole('button',{name:'最大化窗口',exact:true}).waitFor();assert.equal(await count(page,'plugin:window|toggle_maximize'),3);
  await bar.dispatchEvent('mousedown',{button:2,detail:1});assert.equal(await count(page,'plugin:window|start_dragging'),1);
  await page.getByRole('button',{name:'关闭窗口',exact:true}).hover();const hover=await page.locator('.window-close').evaluate(el=>({bg:getComputedStyle(el).backgroundColor,border:getComputedStyle(el).borderLeftWidth}));assert.equal(hover.bg,'rgb(201, 66, 66)');assert.equal(hover.border,'0px');await page.screenshot({path:path.join(__dirname,'close-hover.png')});
  await page.getByLabel('试卷名称',{exact:true}).fill('未保存的合成试卷');await page.waitForFunction(()=>window.__dirty());await page.evaluate(()=>window.__sync());
  await page.evaluate(()=>window.__deferSync=true);await page.getByRole('button',{name:'关闭窗口',exact:true}).click();await page.waitForFunction(()=>!!window.__releaseSync);assert.equal(await count(page,'plugin:window|close'),0);
  await page.getByRole('button',{name:'关闭窗口',exact:true}).click();assert.equal(await count(page,'plugin:window|close'),0);
  await page.evaluate(()=>{window.__deferSync=false;window.__releaseSync();});await page.getByRole('dialog',{name:'退出前保存与等待',exact:true}).waitFor();assert.equal(await count(page,'plugin:window|close'),1);assert.equal(await count(page,'app_exit'),0);await page.getByRole('button',{name:'取消退出',exact:true}).click();assert.equal(await page.getByLabel('试卷名称',{exact:true}).inputValue(),'未保存的合成试卷');
  const failed=await open();await failed.evaluate(()=>window.__failSync=true);await failed.getByRole('button',{name:'关闭窗口',exact:true}).click();await failed.getByText(/无法关闭窗口：合成同步失败/).waitFor();assert.equal(await count(failed,'plugin:window|close'),0);
  await failed.evaluate(()=>window.__failSync=false);await failed.getByRole('button',{name:'关闭窗口',exact:true}).click();await failed.waitForFunction(()=>window.__calls.some(c=>c.command==='app_exit'));
  const fallback=await browser.newPage();await fallback.goto('about:blank');await fallback.setContent(`<style>${css}</style><div id="root"></div>`);const fallbackBundle=await compile(`import React from'react';import{createRoot}from'react-dom/client';import WindowTopbar from'./src/WindowTopbar';createRoot(document.getElementById('root')).render(React.createElement(WindowTopbar,{page:'我的题库',onError:()=>{}}));`);await fallback.addScriptTag({content:fallbackBundle.outputFiles[0].text});await fallback.locator('.window-breadcrumb').waitFor();assert.equal(await fallback.locator('.window-control').count(),0);
  assert.deepEqual(errors,[]);fs.writeFileSync(path.join(__dirname,'ui-proof.json'),JSON.stringify({status:'passed',dimensions,seamless_buttons:true,native_actions_and_resize_state:true,drag_and_double_click:true,dirty_close_waits_for_sync:true,cancel_preserves_edits:true,failed_sync_blocks_close:true,clean_close_uses_existing_exit:true,browser_fallback:true,actual_user_data_touched:false,errors},null,2));console.log('PASS frameless controls, seamless layout at three sizes, drag, resize and protected close');
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
