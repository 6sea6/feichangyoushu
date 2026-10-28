import {useLayoutEffect,useRef}from 'react';
import {flushSync}from 'react-dom';
import {isDesktop,setUnsavedState}from './service';
type Entry={dirty:boolean;save:()=>Promise<boolean>};
const entries=new Map<string,Entry>();const listeners=new Set<()=>void>();
let nativeRevision=0;let nativeSync:Promise<void>=Promise.resolve();
function queueNativeState():Promise<void>{
    const revision=++nativeRevision;
    nativeSync=nativeSync.catch(()=>{}).then(async()=>{
        if(revision===nativeRevision&&isDesktop())await setUnsavedState(hasUnsavedChanges());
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
export function useUnsavedChanges(key:string,dirty:boolean,save:()=>Promise<unknown>){
    const latest=useRef(save);latest.current=save;
    useLayoutEffect(()=>{
        const entry={dirty,save:async()=>Boolean(await latest.current())};entries.set(key,entry);changed();
        return()=>{if(entries.get(key)===entry){entries.delete(key);changed();}};
    },[key,dirty]);
}
export async function saveUnsavedChanges(){
    for(const[key,entry]of [...entries]){
        if(!entry.dirty)continue;
        if(!await entry.save())return false;
        // Commit the editor's acknowledged baseline before deciding whether exit is safe.
        // Never mark a still-dirty draft clean: it may have changed during the save.
        flushSync(()=>{});
        if(entries.get(key)?.dirty)return false;
    }
    return !hasUnsavedChanges();
}
