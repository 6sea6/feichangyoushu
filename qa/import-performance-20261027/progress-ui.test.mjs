import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {readFile} from 'node:fs/promises';
const require=createRequire(new URL('../../frontend/package.json',import.meta.url));
const {build}=require('esbuild');
const {chromium}=createRequire('C:/Users/MSI-NB/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/package.json')('playwright');
const bundle=await build({stdin:{contents:"import React from 'react';import{createRoot}from'react-dom/client';import App from './src/App';createRoot(document.getElementById('root')).render(React.createElement(App));",resolveDir:fileURLToPath(new URL('../../frontend/',import.meta.url))},bundle:true,write:false,format:'iife',jsx:'automatic',define:{'process.env.NODE_ENV':'"production"'}});
const browser=await chromium.launch({channel:'msedge',headless:true});
try{
 const page=await browser.newPage({viewport:{width:1440,height:1000}}),errors=[];page.on('pageerror',e=>{errors.push(e.message);console.log('PAGE ERROR',e.message)});
 await page.goto('about:blank');await page.evaluate(()=>{
  globalThis.isTauri=true;Object.defineProperty(globalThis,'localStorage',{value:{getItem:()=>null,setItem:()=>{}},configurable:true});window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:()=>{}};const handlers=new Map(),events=new Map();let next=1;
  window.__TAURI_INTERNALS__={transformCallback:callback=>{const id=next++;handlers.set(id,callback);return id},unregisterCallback:id=>handlers.delete(id),invoke:async(command,args)=>{
   if(command==='plugin:event|listen'){const id=next++;events.set(id,args);return id}
   if(command==='plugin:event|unlisten'){events.delete(args.eventId);return}
   if(command==='metadata_get')return {counts:{questions:1},workspace_warnings:[],groups:[],chapters:[],lessons:[],sections:[],knowledge:[],methods:[]};
   if(command==='questions_list')return {items:[],total:0,page:1,page_size:16};
   if(command==='tasks_list')return [];
   if(command==='app_state')return {busy:false,dirty:false};
   if(command==='package_preview')return new Promise(resolve=>globalThis.finishPreview=resolve);
   return null;
  }};
  globalThis.emitTask=(stage,progress,status='running')=>{for(const [id,args]of events)if(args.event==='task-progress')handlers.get(args.handler)?.({event:args.event,id,payload:{id:1,task_id:'a'.repeat(32),kind:'package_preview',status,request:{},stage,progress,can_cancel:true}})};
 });
 const css=await readFile(new URL('../../frontend/src/styles.css',import.meta.url),'utf8');await page.setContent(`<style>${css}</style><div id="root"></div>`);await page.addScriptTag({content:bundle.outputFiles[0].text});
 await page.getByRole('button',{name:'资料导入',exact:true}).click();await page.getByRole('button',{name:'选择数据包并预览',exact:true}).click();await page.waitForFunction(()=>typeof finishPreview==='function');
 await page.evaluate(()=>emitTask('排队中',0,'queued'));
 for(const [stage,percent]of [['解压并检查 ZIP 数据包',5],['校验题图 300/665',45],['对比题目 800/1263',84],['计算目录变化',92]]){
  await page.evaluate(([s,p])=>emitTask(s,p),[stage,percent]);await page.getByRole('progressbar',{name:'数据包预览进度'}).waitFor();assert.equal(await page.getByRole('progressbar',{name:'数据包预览进度'}).getAttribute('value'),String(percent));assert.ok(await page.getByText(`${stage} · ${percent}%`,{exact:true}).count());
 }
 await page.screenshot({path:fileURLToPath(new URL('progress-ui.png',import.meta.url))});
 await page.evaluate(()=>finishPreview({preview_id:'b'.repeat(32),package:{title:'合成更新',revision:2},counts:{new:0,updated:1,unchanged:0,conflicts:0},changes:[],structure:{roots:[],counts:{},before_questions:1,after_questions:1,moves:[]}}));
 await page.getByRole('heading',{name:'合成更新',exact:true}).waitFor();assert.equal(await page.getByRole('progressbar',{name:'数据包预览进度'}).count(),0);assert.deepEqual(errors,[]);console.log('PASS import stage text, percentages and completion cleanup');
}finally{await browser.close()}
