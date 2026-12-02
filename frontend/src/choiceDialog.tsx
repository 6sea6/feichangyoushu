import {useEffect,useState}from 'react';
import type {ReactNode}from 'react';
import {Modal}from './Modal';

export type Choice<T extends string>={id:T;label:string;tone?:'primary'|'danger'};
type Request={key:number;title:string;message:ReactNode;choices:Choice<string>[];resolve:(id:string|null)=>void};
let listener:((request:Request|null)=>void)|undefined;
const queue:Request[]=[];let sequence=0;

/** Asks the user to pick one explicit action. Escape, backdrop and the close button return null. */
export function askChoice<T extends string>(title:string,message:ReactNode,choices:Choice<T>[]):Promise<T|null>{
 return new Promise(resolve=>{
  if(!listener){resolve(null);return;}
  queue.push({key:++sequence,title,message,choices,resolve:id=>resolve(id as T|null)});
  if(queue.length===1)listener(queue[0]);
 });
}
function settle(id:string|null){const current=queue.shift();current?.resolve(id);listener?.(queue[0]??null);}

export function ChoiceDialogHost(){
 const [request,setRequest]=useState<Request|null>(null);
 useEffect(()=>{listener=setRequest;setRequest(queue[0]??null);return()=>{if(listener===setRequest)listener=undefined;};},[]);
 if(!request)return null;
 return <Modal key={request.key} title={request.title} onClose={()=>settle(null)}>
  <div className="choice-message">{request.message}</div>
  <div className="modal-actions">
   <button className="btn" data-autofocus onClick={()=>settle(null)}>取消</button>
   {request.choices.map(choice=><button key={choice.id} className={'btn'+(choice.tone?' '+choice.tone:'')} onClick={()=>settle(choice.id)}>{choice.label}</button>)}
  </div>
 </Modal>;
}
