import {useCallback,useEffect,useRef,useState} from 'react';

/** One submission owns one promise. Leave/exit joins an in-flight save. */
export function useSaveOperation<T, Args extends unknown[]>(operation:(...args:Args)=>Promise<T>) {
 const latest=useRef(operation);latest.current=operation;
 const pending=useRef<Promise<T>|null>(null);
 const [saving,setSaving]=useState(false);
 const alive=useRef(true);
 useEffect(()=>{alive.current=true;return()=>{alive.current=false;};},[]);
 const save=useCallback((...args:Args)=>{
  if(pending.current)return pending.current;
  setSaving(true);
  const request=Promise.resolve().then(()=>latest.current(...args)).finally(()=>{
   if(pending.current===request)pending.current=null;
   if(alive.current)setSaving(false);
  });
  pending.current=request;
  return request;
 },[]);
 return {save,saving,pending,alive};
}

/** Acknowledged fields advance to the server value; subsequent input survives. */
export function mergeAcknowledged<T extends object>(submitted:T,current:T,saved:T):T {
 const next={...saved};
 for(const key of Object.keys(current) as (keyof T)[]) {
  if(JSON.stringify(current[key])!==JSON.stringify(submitted[key]))next[key]=current[key];
 }
 return next;
}
