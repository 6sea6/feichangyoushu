import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {createRequire} from 'node:module';
const require=createRequire(new URL('../../frontend/package.json',import.meta.url));
const ts=require('typescript');
const source=await readFile(new URL('../../frontend/src/service.ts',import.meta.url),'utf8');
const output=ts.transpileModule(source,{compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022}});
const loaded={exports:{}};new Function('exports','require','module',output.outputText)(loaded.exports,require,loaded);
const {api}=loaded.exports;
const previous={window:globalThis.window,isTauri:globalThis.isTauri,localStorage:globalThis.localStorage};
const calls=[];let session='one';let finishRead;let finishWrite;let restored=0;let changes=0;
const json=(method,body)=>({method,body:JSON.stringify(body)});
globalThis.isTauri=true;
globalThis.localStorage={setItem(){throw new Error('storage unavailable');}};
globalThis.window=Object.assign(new EventTarget(),{__TAURI_INTERNALS__:{invoke:async(command,args)=>{
 calls.push({command,args});
 if(command==='workspace_session')return session;
 if(command==='backup_restore_apply'){session='two';return{workspace_session:session,cache_cleanup_pending:true};}
 if(command==='question_get'&&args.id===91)return new Promise(resolve=>{finishRead=()=>resolve({id:91,stem_html:'旧正文'});});
 if(command==='question_update'&&args.id===92)return new Promise(resolve=>{finishWrite=()=>resolve({id:92,revision:2});});
 return{id:7,revision:2};
}}});
window.addEventListener('math-workspace-replaced',()=>restored++);
window.addEventListener('math-questions-changed',()=>changes++);
try{
 const routes=[
  ['/questions',json('POST',{stem_html:'<p>正文</p>'}),'question_create'],
  ['/questions/7',json('PATCH',{notes:'笔记',expected_revision:1}),'question_update'],
  ['/questions/7',{method:'DELETE'},'question_delete'],
  ['/baskets/7',undefined,'baskets_get'],
  ['/baskets',json('POST',{name:'题篮'}),'baskets_create'],
  ['/baskets/7',json('PATCH',{name:'题篮'}),'baskets_update'],
  ['/baskets/7',{method:'DELETE'},'baskets_delete'],
  ['/mistakes/7',undefined,'mistakes_get'],
  ['/mistakes',json('POST',{question_id:7}),'mistakes_create'],
  ['/mistakes/7',json('PATCH',{notes:'笔记'}),'mistakes_update'],
  ['/mistakes/7',{method:'DELETE'},'mistakes_delete'],
  ['/mistakes/7/reviews',json('POST',{note:'复习'}),'mistake_review'],
  ['/packages/apply',json('POST',{preview_id:'p',use_incoming:[]}),'package_apply'],
  ['/content/apply',json('POST',{preview_id:'p'}),'content_apply'],
 ];
 for(const[path,init,command]of routes){await api(path,init);assert.equal(calls.at(-1).command,command);assert.equal(calls.at(-1).args.workspaceSession,'one',command+' must carry the current native session');}
 for(const[path,init]of [['/baskets/7/snapshot',json('POST',{})],['/snapshots/7',undefined]]){
  const before=calls.length;await assert.rejects(api(path,init),/暂不可用/);assert.equal(calls.length,before,'removed snapshot routes cannot invoke native commands');
 }
 const oldRead=api('/questions/91');const oldWrite=api('/questions/92',json('PATCH',{expected_revision:1,notes:'旧提交'}));
 // Observe rejections before releasing deferred native responses.
 const rejectedRead=assert.rejects(oldRead,e=>e.code==='workspace_session_changed');
 const rejectedWrite=assert.rejects(oldWrite,e=>e.code==='workspace_session_changed');
 await Promise.resolve();await Promise.resolve();
 const before=changes;
 await api('/restore/apply',json('POST',{preview_id:'p'}));
 assert.equal(calls.at(-1).args.workspaceSession,'one');assert.equal(restored,1,'storage failure cannot suppress the replacement event');
 finishRead();finishWrite();await rejectedRead;await rejectedWrite;assert.equal(changes,before,'late old mutation response cannot invalidate the new session');
 await api('/baskets/7',json('PATCH',{name:'新会话题篮'}));assert.equal(calls.at(-1).args.workspaceSession,'two');
 assert.equal(calls.filter(call=>call.command==='workspace_session').length,1,'session is fetched once and replaced by the restore acknowledgement');
 console.log(`PASS all ${routes.length} supported gated commands carry a session; removed snapshots never invoke IPC; restore rotates the session despite storage failure and rejects old read/write responses`);
}finally{
 globalThis.window=previous.window;globalThis.isTauri=previous.isTauri;globalThis.localStorage=previous.localStorage;
}
