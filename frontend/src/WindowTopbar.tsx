import {useEffect,useRef,useState,type MouseEvent} from 'react';
import {ChevronRight,Minus,Square,Copy,X} from 'lucide-react';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {isDesktop} from './service';
import {synchronizeUnsavedState} from './unsavedChanges';

export default function WindowTopbar({page,onError}:{page:string;onError:(message:string,error?:boolean)=>void}){
 const desktop=isDesktop();const[maximized,setMaximized]=useState(false);const closing=useRef(false);
 useEffect(()=>{
  if(!desktop)return;
  let disposed=false;let unlisten:(()=>void)|undefined;
  const update=async()=>{try{const value=await getCurrentWindow().isMaximized();if(!disposed)setMaximized(value);}catch(error){if(!disposed)onError(`无法读取窗口状态：${(error as Error).message||String(error)}`,true);}};
  void update();
  void getCurrentWindow().onResized(()=>void update()).then(stop=>{if(disposed)stop();else unlisten=stop;}).catch(error=>{if(!disposed)onError(`无法监听窗口状态：${(error as Error).message||String(error)}`,true);});
  return()=>{disposed=true;unlisten?.();};
 },[desktop,onError]);
 const run=async(action:()=>Promise<unknown>)=>{try{await action();}catch(error){onError(`窗口操作失败：${(error as Error).message||String(error)}`,true);}};
 const toggle=()=>run(async()=>{const window=getCurrentWindow();await window.toggleMaximize();setMaximized(await window.isMaximized());});
 const drag=(event:MouseEvent<HTMLElement>)=>{
  if(!desktop||event.button!==0||(event.target as HTMLElement).closest('button,a,input,select,textarea,[role="button"]'))return;
  event.preventDefault();if(event.detail===2)void toggle();else void run(()=>getCurrentWindow().startDragging());
 };
 const close=async()=>{
  if(closing.current)return;closing.current=true;
  try{await synchronizeUnsavedState();await getCurrentWindow().close();}
  catch(error){onError(`无法关闭窗口：${(error as Error).message||String(error)}`,true);}
  finally{closing.current=false;}
 };
 return <header className="topbar window-topbar" onMouseDown={drag}>
  <div className="window-breadcrumb" aria-label="当前位置"><span>工作空间</span><ChevronRight size={13}/><strong>{page}</strong></div>
  {desktop&&<div className="window-controls" aria-label="窗口控制">
   <button className="window-control" aria-label="最小化窗口" title="最小化" onClick={()=>void run(()=>getCurrentWindow().minimize())}><Minus size={16}/></button>
   <button className="window-control" aria-label={maximized?'还原窗口':'最大化窗口'} title={maximized?'还原':'最大化'} onClick={()=>void toggle()}>{maximized?<Copy size={14}/>:<Square size={14}/>}</button>
   <button className="window-control window-close" aria-label="关闭窗口" title="关闭" onClick={()=>void close()}><X size={18}/></button>
  </div>}
 </header>;
}
