import {useEffect,useState} from 'react';
import {commands,onQuestionsChanged} from '../../service';
import {Button} from '../../shared/ui';
import {Preview} from '../../components/Preview';
import type {Question} from '../../shared/types';
import type {RetrievalInfo,RetrievalPreview} from '../../shared/retrievalTypes';

export function RetrievalImport(){
 const [preview,setPreview]=useState<RetrievalPreview|null>(null),[busy,setBusy]=useState(false),[message,setMessage]=useState('');
 async function select(){setBusy(true);setPreview(null);setMessage('');try{setPreview(await commands.retrieval_preview());}catch(e){setMessage((e as Error).message);}finally{setBusy(false);}}
 async function apply(){if(!preview)return;setBusy(true);try{const r=await commands.retrieval_apply({sidecar:preview.sidecar,token:preview.plan.token});setMessage(`已导入 ${r.applied} 题，${r.unchanged} 题内容一致。正式答案保持原样。`);setPreview(null);}catch(e){setMessage((e as Error).message);}finally{setBusy(false);}}
 return <details><summary>导入离线检索描述与 AI 参考解析</summary><p>正式答案、待审解析与推荐依据分别保存。冲突需重新制包或核对后再导入。</p><Button disabled={busy} onClick={()=>void select()}>选择检索描述文件</Button>
 {preview&&<><p>{preview.plan.items.length} 题；{preview.plan.conflicts} 项冲突</p><ul>{preview.plan.items.map(i=><li key={i.source_key}>题 {i.id}：{({usable:'可用',needs_review:'待复核',abstained:'拒答',unchanged:'内容一致',conflict:'版本冲突'} as Record<string,string>)[i.status]||i.status}{i.has_draft?' · 含 AI 解析草稿':''}{i.draft_summary&&<blockquote>{i.draft_summary}</blockquote>}{i.reasons.length?` · ${i.reasons.join('；')}`:''}</li>)}</ul><Button disabled={busy||preview.plan.conflicts>0} onClick={()=>void apply()}>确认导入</Button><Button disabled={busy} onClick={()=>setPreview(null)}>取消</Button></>}{message&&<p role="status">{message}</p>}</details>;
}

export function SolutionDraftPanel({question,onSaved,disabled=false}:{question:Question;onSaved:(q:Question)=>void;disabled?:boolean}){
 const [info,setInfo]=useState<RetrievalInfo|null>(null),[html,setHtml]=useState(''),[error,setError]=useState(''),[busy,setBusy]=useState(false),[refresh,setRefresh]=useState(0);
 useEffect(()=>onQuestionsChanged(c=>{if(!c.ids||c.ids.includes(question.id))setRefresh(n=>n+1);}),[question.id]);
 useEffect(()=>{let live=true;setInfo(null);setError('');commands.retrieval_question({id:question.id}).then(v=>{if(live){setInfo(v);setHtml(v.draft?.draft.html||'');}},e=>{if(live)setError(e.message);});return()=>{live=false};},[question.id,question.revision,refresh]);
 async function review(action:'adopt'|'reject'){if(!info?.draft)return;setBusy(true);setError('');try{await commands.solution_review({request:{id:info.id,source_key:info.source_key,expected_revision:info.expected_revision,content_digest:info.content_digest,profile_revision:info.draft.profile_revision,action,html:action==='adopt'?html:null}});const q=await commands.question_get({id:question.id});onSaved(q);setRefresh(n=>n+1);}catch(e){setError((e as Error).message);}finally{setBusy(false);}}
 if(!info?.draft&&!error)return null;
 const pending=info?.draft?.state==='pending';
 return <section className="answer-preview" aria-label="AI解析审核"><h4>AI 参考解析</h4>{disabled&&<p>请先保存或撤销当前题目修改，再审核解析。</p>}{error&&<p role="alert">{error}</p>}{info?.draft&&<>
 <p>{({pending:'待教师审核',blocked:'校验未通过，暂不展示',stale:'正文或题图已变化，草稿已过期',rejected:'教师已隐藏',adopted:'已采纳为正式答案'} as Record<string,string>)[info.draft.state]}</p>
 {pending&&<><p>教师版仅在没有正式答案时显示此解析，并附带【AI参考解析（待教师审核）】；学生版不显示答案。</p>
 {!question.answer_html?.trim()&&<Preview html={info.teacher_answer_html||''} height={240} title="教师版待审解析预览"/>}
 <details><summary>编辑后审核采纳</summary><textarea aria-label="AI解析HTML" rows={8} value={html} onChange={e=>setHtml(e.target.value)}/><Preview html={html} height={200} title="编辑后的解析"/></details>
 <Button disabled={disabled||busy||!!question.answer_html?.trim()||!html.trim()} onClick={()=>void review('adopt')}>审核采纳（去掉 AI 备注）</Button><Button disabled={disabled||busy} onClick={()=>void review('reject')}>拒绝并隐藏</Button>
 </>}</>}</section>;
}

export function RecommendationFeedbackButtons({original,candidate,originalScope='整题',candidateScope='整题'}:{original:number;candidate:number;originalScope?:string;candidateScope?:string}){
 const [message,setMessage]=useState(''),[busy,setBusy]=useState(false),[scope,setScope]=useState(originalScope),[otherScope,setOtherScope]=useState(candidateScope),[parts,setParts]=useState(false);
 useEffect(()=>{setMessage('');setParts(false);setScope(originalScope);setOtherScope(candidateScope);},[original,candidate,originalScope,candidateScope]);
 async function save(verdict:'pair'|'part'|'reject'){setBusy(true);try{const [a,b]=await Promise.all([commands.retrieval_question({id:original}),commands.retrieval_question({id:candidate})]);await commands.recommendation_feedback({request:{original,candidate,original_digest:a.content_digest,candidate_digest:b.content_digest,original_scope:verdict==='part'?scope:originalScope,candidate_scope:verdict==='part'?otherScope:candidateScope,verdict}});setMessage('已保存教师纠偏');setParts(false);}catch(e){setMessage((e as Error).message);}finally{setBusy(false);}}
 return <div className="practice-actions" onClick={e=>e.stopPropagation()}><Button disabled={busy} onClick={()=>void save('pair')}>能配练</Button><Button disabled={busy} onClick={()=>setParts(!parts)}>仅某问</Button><Button disabled={busy} onClick={()=>void save('reject')}>不相同</Button>{parts&&<><label>原题作用域<input value={scope} placeholder="第（1）问" onChange={e=>setScope(e.target.value)}/></label><label>配题作用域<input value={otherScope} onChange={e=>setOtherScope(e.target.value)}/></label><Button disabled={busy} onClick={()=>void save('part')}>保存分问关系</Button></>}{message&&<span role="status">{message}</span>}</div>;
}

export function RelatedPractice({id,onOpen}:{id:number;onOpen:(id:number)=>void}){
 const [open,setOpen]=useState(false),[items,setItems]=useState<Question[]|null>(null),[error,setError]=useState(''),[refresh,setRefresh]=useState(0);
 useEffect(()=>onQuestionsChanged(()=>setRefresh(n=>n+1)),[]);
 useEffect(()=>{setItems(null);setError('');if(!open)return;let live=true;commands.recommendations_list({questionId:id,limit:12}).then(r=>{if(live)setItems(r.references||[]);},e=>{if(live)setError(e.message);});return()=>{live=false};},[id,open,refresh]);
 return <details onToggle={e=>setOpen(e.currentTarget.open)}><summary>主动查看相关步骤练习（整题可能不同）</summary>{error&&<p role="alert">{error}</p>}{items?.map(q=><article key={q.id}><p>{q.original_scope} → {q.candidate_scope}：{q.recommendation_reason}</p><Button onClick={()=>onOpen(q.id)}>查看题 {q.id}</Button><RecommendationFeedbackButtons original={id} candidate={q.id} originalScope={q.original_scope} candidateScope={q.candidate_scope}/></article>)}{items?.length===0&&<p>暂无经检验的相关步骤描述。</p>}</details>;
}

export function TeacherAnswerPreview({id}:{id:number}){
 const [open,setOpen]=useState(false),[html,setHtml]=useState<string|null>(null),[error,setError]=useState(''),[refresh,setRefresh]=useState(0);
 useEffect(()=>onQuestionsChanged(c=>{if(!c.ids||c.ids.includes(id))setRefresh(n=>n+1);}),[id]);
 useEffect(()=>{if(!open)return;let live=true;setHtml(null);commands.retrieval_question({id}).then(r=>{if(live)setHtml(r.teacher_answer_html||'');},e=>{if(live)setError(e.message);});return()=>{live=false;};},[id,open,refresh]);
 return <details onToggle={e=>setOpen(e.currentTarget.open)}><summary>展开教师参考解析</summary>{error&&<p role="alert">{error}</p>}{html&&<Preview html={html} height={240} title="教师参考解析预览"/>}{html===''&&<p>暂无可展示解析，过期或待复核草稿不展示。</p>}</details>;
}
