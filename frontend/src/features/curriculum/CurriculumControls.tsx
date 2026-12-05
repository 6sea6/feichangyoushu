import {useEffect,useState,useRef} from 'react';
import {commands,onQuestionsChanged} from '../../service';
import type {CurriculumNode,QuestionCurriculum} from '../../shared/curriculumTypes';
import type {Question} from '../../shared/types';
import {Button} from '../../shared/ui';
import {QuestionPreview} from '../mistakes/PracticeCoverage';

export function useCurriculum(){
 const [nodes,setNodes]=useState<CurriculumNode[]>([]),[error,setError]=useState('');
 useEffect(()=>{const c=new AbortController();commands.curriculum_tree({},c.signal).then(r=>{if(!c.signal.aborted){setNodes(r.nodes);setError('');}},e=>{if(!c.signal.aborted)setError(e.message);});return()=>c.abort();},[]);
 return {nodes,error};
}
export function nodeLabel(n:CurriculumNode){return `${n.code?`${n.code} `:''}${n.title}${n.optional?'（选学）':''}`;}
export function CurriculumPicker({nodes,value,onChange,disabled=false,label='教材内容'}:{nodes:CurriculumNode[];value:string;onChange:(id:string)=>void;disabled?:boolean;label?:string}){
 const path:CurriculumNode[]=[];let current=nodes.find(n=>n.id===value);const seen=new Set<string>();
 while(current&&current.kind!=='edition'&&!seen.has(current.id)){path.unshift(current);seen.add(current.id);current=nodes.find(n=>n.id===current!.parent_id);}
 const levels=[nodes.find(n=>n.kind==='edition')?.id,...path.map(n=>n.id)].filter(Boolean) as string[];
 return <div className="curriculum-selects" aria-label={label}>{levels.map((parent,i)=>{
  const children=nodes.filter(n=>n.parent_id===parent).sort((a,b)=>a.order-b.order);if(!children.length)return null;
  return <select key={parent} aria-label={`${label}第${i+1}级`} disabled={disabled} value={path[i]?.id??''} onChange={e=>onChange(e.target.value||(i?parent:''))}>
   <option value="">{i?'本级全部内容':'全部册次'}</option>{children.map(n=><option key={n.id} value={n.id}>{nodeLabel(n)}</option>)}
  </select>;
 })}</div>;
}
const originNames:Record<string,string>={lesson_inherited:'课时自然归位',lesson_confirmed:'课时已确认归位',chapter_range:'仅章范围，待细分',question_explicit:'单题明确归位'};
export function PlacementText({info,nodes}:{info:QuestionCurriculum;nodes:CurriculumNode[]}){
 return <p className="muted">{info.placements.length?info.placements.map(p=>`${p.scope} · ${nodeLabel(nodes.find(n=>n.id===p.node_id)??{title:p.node_id,code:null,optional:false} as CurriculumNode)}（${originNames[p.origin]}）`).join('；'):'待归位：尚无明确教材归属'}</p>;
}
export function QuestionPlacement({id}:{id:number}){
 const {nodes,error:treeError}=useCurriculum();const [info,setInfo]=useState<QuestionCurriculum>(),[node,setNode]=useState(''),[scope,setScope]=useState('整题'),[error,setError]=useState(''),[busy,setBusy]=useState(false),[refresh,setRefresh]=useState(0);
 useEffect(()=>{setNode('');setScope('整题');setError('');},[id]);
 useEffect(()=>onQuestionsChanged(()=>setRefresh(n=>n+1)),[]);
 useEffect(()=>{const c=new AbortController();setInfo(undefined);commands.curriculum_question({id},c.signal).then(v=>{if(!c.signal.aborted)setInfo(v);},e=>{if(!c.signal.aborted)setError(e.message);});return()=>c.abort();},[id,refresh]);
 const valid=nodes.some(n=>n.id===node&&!['edition','volume'].includes(n.kind));
 async function apply(reset=false){if(!info)return;setBusy(true);setError('');try{await commands.curriculum_place({request:{targets:[{id,source_key:info.source_key,expected_revision:info.question_revision,expected_binding_revision:info.binding_revision}],scope,node_ids:reset?[]:[node],reset}});}catch(e){setError((e as Error).message);}finally{setBusy(false);}}
 return <details className="curriculum-question"><summary>教材归属（独立保存）</summary>{info&&<PlacementText info={info} nodes={nodes}/>}
  <CurriculumPicker nodes={nodes} value={node} onChange={setNode} disabled={busy}/>
  <label>归位范围 <select value={scope} onChange={e=>setScope(e.target.value)} disabled={busy}><option>整题</option>{info?.scopes.filter(s=>s!=='整题').map(s=><option key={s}>{s}</option>)}</select></label>
  <Button disabled={busy||!info||!valid} onClick={()=>void apply()}>保存教材归属</Button><Button disabled={busy||!info} onClick={()=>void apply(true)}>恢复课时继承</Button>
  {(error||treeError)&&<p role="alert">{error||treeError}</p>}
 </details>;
}
export function CurriculumBrowse({id,onOpen,onAdd}:{id:number;onOpen:(id:number)=>void;onAdd?:(id:number)=>void}){
 const [items,setItems]=useState<Question[]>(),[error,setError]=useState(''),[busy,setBusy]=useState(false);
 const run=useRef(0);
 useEffect(()=>{++run.current;setBusy(false);setItems(undefined);setError('');return()=>{++run.current;};},[id]);
 useEffect(()=>onQuestionsChanged(()=>{++run.current;setBusy(false);setItems(undefined);setError('');}),[]);
 async function load(){const seq=++run.current;setBusy(true);setError('');try{const r=await commands.curriculum_browse({id,limit:20});if(seq===run.current)setItems(r.items);}catch(e){if(seq===run.current)setError((e as Error).message);}finally{if(seq===run.current)setBusy(false);}}
 return <details className="curriculum-browse"><summary onClick={()=>{if(!items&&!busy)void load();}}>主动浏览同教材内容（不保证同类）</summary>
  <p className="muted">这里只表示教材范围相同，不作为可靠相似练习。</p>{busy&&<p role="status">正在读取教材范围…</p>}{error&&<p role="alert">{error} <Button onClick={()=>void load()}>重试</Button></p>}
  {items?.length===0&&<p>尚无同教材内容，可先为题目归位。</p>}
  {items?.map(q=><article key={q.id} className="practice-candidate"><strong>题 {q.id}</strong><QuestionPreview question={q} label={`题 ${q.id}`}/><Button onClick={()=>onOpen(q.id)}>查看题目</Button>{onAdd&&<Button onClick={()=>onAdd(q.id)}>加入题篮</Button>}</article>)}
 </details>;
}
