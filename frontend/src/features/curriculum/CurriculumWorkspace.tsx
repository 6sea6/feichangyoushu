import {RetrievalImport} from '../retrieval/RetrievalControls';
import {useEffect,useState} from 'react';
import {commands,onQuestionsChanged} from '../../service';
import type {Question} from '../../shared/types';
import type {QuestionCurriculum} from '../../shared/curriculumTypes';
import {Button} from '../../shared/ui';
import {QuestionPreview} from '../mistakes/PracticeCoverage';
import {CurriculumPicker,PlacementText,useCurriculum,nodeLabel} from './CurriculumControls';
import './curriculum.css';
export function CurriculumWorkspace(){
 const {nodes,error:treeError}=useCurriculum();const [node,setNode]=useState(''),[queue,setQueue]=useState(true),[filterNode,setFilterNode]=useState('');
 const [items,setItems]=useState<Question[]>([]),[infos,setInfos]=useState<Record<number,QuestionCurriculum>>({}),[selected,setSelected]=useState<number[]>([]),[page,setPage]=useState(1),[total,setTotal]=useState(0);
 const [error,setError]=useState(''),[message,setMessage]=useState(''),[busy,setBusy]=useState(false),[loading,setLoading]=useState(false),[refresh,setRefresh]=useState(0);
 useEffect(()=>onQuestionsChanged(()=>setRefresh(n=>n+1)),[]);
 useEffect(()=>{const c=new AbortController();setLoading(true);setError('');setSelected([]);setInfos({});commands.questions_list({filter:{curriculum_unassigned:queue,curriculum_node:filterNode,page,page_size:20}},c.signal).then(async result=>{
  const placements=await Promise.all(result.items.map(q=>commands.curriculum_question({id:q.id},c.signal)));if(c.signal.aborted)return;
  setItems(result.items);setTotal(result.total);setInfos(Object.fromEntries(placements.map(p=>[p.question_id,p])));
 },e=>{if(!c.signal.aborted)setError(e.message);}).catch(e=>{if(!c.signal.aborted)setError(e.message);}).finally(()=>{if(!c.signal.aborted)setLoading(false);});return()=>c.abort();},[queue,filterNode,page,refresh]);
 const valid=nodes.some(n=>n.id===node&&!['edition','volume'].includes(n.kind));
 async function apply(lesson=false,reset=false){
  const chosen=selected.map(id=>infos[id]);if(!chosen.length||chosen.some(i=>!i))return;setBusy(true);setError('');setMessage('');
  try{let result;if(lesson){const i=chosen[0];result=await commands.curriculum_bind_lesson({request:{question_id:i.question_id,source_key:i.source_key,expected_revision:i.question_revision,lesson_key:i.lesson_key,expected_binding_revision:i.lesson_revision,node_ids:reset?[]:[node],reset}});}else{result=await commands.curriculum_place({request:{targets:chosen.map(i=>({id:i.question_id,source_key:i.source_key,expected_revision:i.question_revision,expected_binding_revision:i.binding_revision})),scope:'整题',node_ids:reset?[]:[node],reset}});}
   setMessage(`已保存 ${result.count} 道题的教材归属，题目正文和旧标签保持原样。`);
  }catch(e){setError(`${(e as Error).message}。请刷新后重新勾选。`);}finally{setBusy(false);}
 }
 function branch(parent:string):React.ReactNode{return nodes.filter(n=>n.parent_id===parent).sort((a,b)=>a.order-b.order).map(n=><details key={n.id}><summary><button className="text-link" onClick={e=>{e.preventDefault();setFilterNode(n.id);setQueue(false);setPage(1);}}>{nodeLabel(n)}</button></summary>
  {n.printed_page&&<small>教材第 {n.printed_page} 页 · 实书核验</small>}<div className="taxonomy-branch">{branch(n.id)}</div></details>);}
 return <section className="taxonomy-page"><header><h1>教材内容与归位</h1><Button onClick={()=>setRefresh(n=>n+1)}>刷新</Button></header>
  <p>课时练习按教材自然归位，综合卷可单独确认；课时来源目录与旧标签仍然保留。</p>
  <RetrievalImport/><div className="taxonomy-columns"><aside className="taxonomy-tree" aria-label="人教版教材树">{nodes.find(n=>n.kind==='edition')&&branch(nodes.find(n=>n.kind==='edition')!.id)}<p className="muted">按提供的六册实书核验，部分版权页信息不完整。</p></aside>
  <section className="taxonomy-detail"><label><input type="checkbox" checked={queue} onChange={e=>{setQueue(e.target.checked);setPage(1);}}/> 待归位综合卷及未明确归属题</label>
   <CurriculumPicker nodes={nodes} value={filterNode} onChange={n=>{setFilterNode(n);setPage(1);}} label="浏览教材范围"/>
   <fieldset disabled={busy||loading}><legend>勾选题目的归位目标</legend><CurriculumPicker nodes={nodes} value={node} onChange={setNode} label="归位目标"/>
    <Button disabled={!selected.length||!valid} onClick={()=>void apply()}>归位所选题（{selected.length}）</Button>
    <Button disabled={selected.length!==1||!valid} onClick={()=>void apply(true)}>将所选题的来源课时默认归位</Button>
    <Button disabled={!selected.length} onClick={()=>void apply(false,true)}>恢复所选题的课时继承</Button>
    <Button disabled={selected.length!==1} onClick={()=>void apply(true,true)}>恢复来源课时自动归位</Button>
   </fieldset>
   {(error||treeError)&&<p role="alert">{error||treeError}</p>}{message&&<p role="status">{message}</p>}
   {loading?<p role="status">正在读取归位状态…</p>:<><p>共 {total} 题；第 {page} 页</p>{items.map(q=><article key={q.id} className="taxonomy-card">
    <label><input type="checkbox" disabled={busy||!infos[q.id]} checked={selected.includes(q.id)} onChange={e=>setSelected(e.target.checked?[...selected,q.id]:selected.filter(id=>id!==q.id))}/> 题 {q.id} · {q.chapter} / {q.lesson}</label>
    {infos[q.id]&&<PlacementText info={infos[q.id]} nodes={nodes}/>}<QuestionPreview question={q} label={`题 ${q.id}`}/>
   </article>)}{!items.length&&<p>当前范围没有待归位题目。</p>}</>}
   <Button disabled={loading||busy||page===1} onClick={()=>setPage(p=>p-1)}>上一页</Button><Button disabled={loading||busy||page*20>=total} onClick={()=>setPage(p=>p+1)}>下一页</Button>
  </section></div></section>;
}
