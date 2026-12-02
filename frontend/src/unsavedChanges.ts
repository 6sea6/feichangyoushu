import {useLayoutEffect,useRef}from 'react';
import {flushSync}from 'react-dom';
import {setUnsavedState,workspaceGeneration}from './service';
type Entry={dirty:boolean;save:()=>Promise<boolean>;discard:()=>void;pending:()=>Promise<unknown>|null};
const entries=new Map<string,Entry>();const listeners=new Set<()=>void>();
let nativeRevision=0;let nativeSync:Promise<void>=Promise.resolve();
function queueNativeState():Promise<void>{
    const revision=++nativeRevision;
    nativeSync=nativeSync.catch(()=>{}).then(async()=>{
        if(revision===nativeRevision)await setUnsavedState(hasUnsavedChanges());
    });
    return nativeSync;
}
export async function synchronizeUnsavedState():Promise<void>{
    let pending=queueNativeState();
    for(;;){await pending;if(pending===nativeSync)return;pending=nativeSync;}
}
function changed(){void queueNativeState().catch(()=>{});for(const listener of listeners)listener();}
export function hasUnsavedChanges(){return [...entries.values()].some(entry=>entry.dirty);}
export function subscribeUnsavedChanges(listener:()=>void){listeners.add(listener);listener();return()=>{listeners.delete(listener);};}
export function useUnsavedChanges(key:string,dirty:boolean,save:()=>Promise<unknown>,discard:()=>void=()=>{},pending:()=>Promise<unknown>|null=()=>null){
    const latest=useRef(save);latest.current=save;
    const discardRef=useRef(discard);discardRef.current=discard;
    const pendingRef=useRef(pending);pendingRef.current=pending;
    useLayoutEffect(()=>{
        const entry={dirty,save:async()=>Boolean(await latest.current()),discard:()=>discardRef.current(),pending:()=>pendingRef.current()};entries.set(key,entry);changed();
        return()=>{if(entries.get(key)===entry){entries.delete(key);changed();}};
    },[key,dirty]);
}
export async function saveUnsavedChanges(matches:(key:string)=>boolean=()=>true){
    for(const[key,entry]of [...entries]){
        if(!matches(key))continue;
        if(entry.dirty){
            if(!await entry.save())return false;
        }else{
            await entry.pending();
        }
        // Each editor commits its acknowledged baseline before resolving the save.
        if(entries.get(key)?.dirty)return false;
    }
    return ![...entries].some(([key,entry])=>matches(key)&&entry.dirty);
}
/** Keys of drafts that currently differ from their saved state. */
export function unsavedKeys(){return [...entries].filter(([,entry])=>entry.dirty).map(([key])=>key);}
/** Explicitly abandons matching drafts after any in-flight save settles. */
export async function discardUnsavedChanges(matches:(key:string)=>boolean=()=>true){
    const relevant=()=>[...entries].filter(([key])=>matches(key));
    await Promise.allSettled(relevant().map(([,entry])=>entry.pending()).filter(Boolean));
    flushSync(()=>{for(const[,entry]of relevant())entry.discard();});
}

type Choice='save'|'discard'|'cancel';
type SwitchRequest={message:string;busy?:boolean;choose:(choice:Choice)=>void};
let switchListener:((request:SwitchRequest|null)=>void)|undefined;
let switchQueue:Promise<unknown>=Promise.resolve();
export function subscribeObjectSwitch(listener:(request:SwitchRequest|null)=>void){switchListener=listener;return()=>{if(switchListener===listener)switchListener=undefined;};}
/** Shared object replacement contract. Persistent pages can select only the replaced drafts. */
export function coordinateUnsaved(action:()=>void|Promise<void>,matches:(key:string)=>boolean=()=>true,message='当前有未保存修改，请先处理再继续。'){
 const generation=workspaceGeneration();
 const run=async()=>{
  if(generation!==workspaceGeneration())return false;
  try{
   const relevant=()=>[...entries].filter(([key])=>matches(key));
   if(relevant().some(([,entry])=>entry.dirty)){
    const choice=await new Promise<Choice>(choose=>{if(switchListener)switchListener({message,choose});else choose('cancel');});
    if(choice==='cancel')return false;
    switchListener?.({message:'正在处理未保存修改…',busy:true,choose:()=>{}});
    if(choice==='save'){
     if(!await saveUnsavedChanges(matches))return false;
    }else{
     await discardUnsavedChanges(matches);
    }
   }else{
    await Promise.allSettled(relevant().map(([,entry])=>entry.pending()).filter(Boolean));
    if(relevant().some(([,entry])=>entry.dirty))return false;
   }
   if(generation!==workspaceGeneration())return false;
   await action();return true;
  }finally{switchListener?.(null);}
 };
 const request=switchQueue.then(run,run);switchQueue=request.catch(()=>false);return request;
}
