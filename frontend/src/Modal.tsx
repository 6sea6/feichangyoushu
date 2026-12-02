import {useLayoutEffect,useRef}from 'react';
import type {ReactNode}from 'react';
import {X}from 'lucide-react';

// Dialogs open in time order. Only the topmost one reacts to Escape, Tab and backdrop clicks,
// so closing a confirmation never also closes the editor underneath it.
const stack:symbol[]=[];
let previousOverflow='';
const focusable='button:not([disabled]),[href],input:not([disabled]),select:not([disabled]),textarea:not([disabled]),summary,[tabindex]:not([tabindex="-1"])';

/** Registers a dialog layer: initial focus, focus trap, top-only Escape and focus return. */
export function useDialogLayer(ref:{current:HTMLElement|null},onEscape:()=>void){
 const escape=useRef(onEscape);escape.current=onEscape;
 const layer=useRef<symbol|null>(null);
 useLayoutEffect(()=>{
  if(!stack.length){
   previousOverflow=document.body.style.overflow;
   document.body.style.overflow='hidden';
  }
  const id=Symbol('dialog');stack.push(id);layer.current=id;
  const previous=document.activeElement as HTMLElement|null;
  const root=ref.current;
  (root?.querySelector<HTMLElement>('[data-autofocus]')??root)?.focus({preventScroll:true});
  const keydown=(event:KeyboardEvent)=>{
   if(stack[stack.length-1]!==id)return;
   if(event.key==='Escape'){
    // An IME uses Escape to dismiss its candidate list; that keystroke must not close the dialog.
    if(event.isComposing||event.keyCode===229)return;
    event.preventDefault();event.stopPropagation();escape.current();return;
   }
   if(event.key!=='Tab'||!root)return;
   const items=[...root.querySelectorAll<HTMLElement>(focusable)].filter(item=>item.offsetParent!==null);
   if(!items.length){event.preventDefault();root.focus();return;}
   const first=items[0],last=items[items.length-1],active=document.activeElement;
   if(!root.contains(active)){event.preventDefault();first.focus();}
   else if(event.shiftKey&&(active===first||active===root)){event.preventDefault();last.focus();}
   else if(!event.shiftKey&&active===last){event.preventDefault();first.focus();}
  };
  document.addEventListener('keydown',keydown,true);
  return()=>{
   document.removeEventListener('keydown',keydown,true);
   const wasTop=stack[stack.length-1]===id;
   const index=stack.indexOf(id);if(index>=0)stack.splice(index,1);
   if(!stack.length)document.body.style.overflow=previousOverflow;
   if(wasTop&&previous?.isConnected)previous.focus({preventScroll:true});
  };
 },[ref]);
 return ()=>layer.current!==null&&stack[stack.length-1]===layer.current;
}

export function Modal({title,children,onClose,wide=false,closable=true}:{title:string;children:ReactNode;onClose:()=>void;wide?:boolean;closable?:boolean}){
 const ref=useRef<HTMLElement>(null);
 const close=useRef(onClose);close.current=onClose;
 const isTop=useDialogLayer(ref,()=>{if(closable)close.current();});
 return <div className="modal-backdrop" onMouseDown={e=>{if(e.target===e.currentTarget&&closable&&isTop())close.current();}}>
  <section ref={ref} tabIndex={-1} className={'modal'+(wide?' wide':'')} role="dialog" aria-modal="true" aria-label={title}>
   <div className="modal-head"><h2>{title}</h2>{closable&&<button className="icon-btn" aria-label="关闭" onClick={()=>close.current()}><X/></button>}</div>
   {children}
  </section>
 </div>;
}
