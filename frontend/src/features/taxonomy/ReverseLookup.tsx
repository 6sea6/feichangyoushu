import {useEffect,useRef,useState} from 'react';
import {commands,onQuestionsChanged} from '../../service';
import {Button,Field} from '../../shared/ui';
import {Preview} from '../../components/Preview';
import type {LookupResult,TaxonomyTerm} from '../../shared/types';

export function ReverseLookup({term}:{term:TaxonomyTerm}) {
  const [keywords,setWords]=useState(''),[examples,setExamples]=useState('');
  const [result,setResult]=useState<LookupResult>(),[selected,select]=useState<number[]>([]);
  const [open,setOpen]=useState<number>(),[busy,setBusy]=useState(false),[message,notify]=useState(''),[error,setError]=useState('');
  const run=useRef(0);
  function clear(){++run.current;setBusy(false);setResult(undefined);select([]);setOpen(undefined);notify('');setError('');}
  useEffect(()=>{const off=onQuestionsChanged(()=>{clear();});return ()=>{++run.current;off();};},[]);
  const split=(s:string)=>s.trim().split(/[\s,，、]+/).filter(Boolean);
  async function lookup(){
    clear();
    const seq=run.current;
    try {
      const ids=split(examples).map(Number);
      if(ids.some(id=>!Number.isSafeInteger(id)||id<=0))throw Error('例题号必须为正整数');
      setBusy(true);
      const reply=await commands.taxonomy_reverse_lookup({request:{term_id:term.id,keywords:split(keywords),example_ids:ids,limit:100}});
      if(seq===run.current)setResult(reply);
    }catch(e){if(seq===run.current)setError((e as Error).message);}finally{if(seq===run.current)setBusy(false);}
  }
  async function apply(){
    const targets=result?.items.filter(i=>selected.includes(i.question.id)).map(({question:q})=>({id:q.id,source_key:q.source_key,expected_revision:q.revision}));
    if(!targets?.length)return;
    setBusy(true);setError('');
    try {
      const reply=await commands.questions_batch_tag({request:{targets,[term.kind==='method'?'methods':'knowledge']:{add:[term.id]}}});
      clear();notify('已为 '+reply.changed_ids.length+' 道题补标。');
    }catch(e){clear();setError((e as Error).message+'。请重新反查后勾选。');}
    finally{setBusy(false);}
  }
  return <section className="taxonomy-lookup"><h3>反查旧库</h3>
    <Field label="补充关键词"><input placeholder="可选，用空格分隔" value={keywords} disabled={busy} onChange={e=>{clear();setWords(e.target.value);}}/></Field>
    <Field label="例题号"><input placeholder="可选，如 12、35" value={examples} disabled={busy} onChange={e=>{clear();setExamples(e.target.value);}}/></Field>
    <Button onClick={()=>void lookup()} disabled={busy}>反查旧库</Button>
    {message && <p role="status">{message}</p>}{error && <p role="alert">{error}</p>}
    {result && <><p>可靠证据命中 {result.total} 道。请核对题干后勾选；弱检索命中仅供浏览。</p>
      {result.items.map(({question:q,reasons})=><article key={q.id} className="taxonomy-card">
        <label><input type="checkbox" aria-label={'选择题 '+q.id} disabled={busy} checked={selected.includes(q.id)}
          onChange={e=>select(e.target.checked?[...selected,q.id]:selected.filter(id=>id!==q.id))}/> <strong>题 {q.id}</strong> · 版本 {q.revision}</label>
        <p>{(q.plain_text || q.lesson || '').slice(0,140)}</p><small>{reasons.join('；')}</small>
        <button type="button" className="btn" onClick={()=>setOpen(open===q.id?undefined:q.id)}>查看题干 {q.id}</button>
        {open===q.id && <Preview question={q} autoHeight/>}
      </article>)}
      {!!result.references?.length && <details><summary>弱检索参考（{result.references.length}，不作为可靠补标依据）</summary>{result.references.map(({question:q,reasons})=><article key={q.id}><strong>题 {q.id}</strong><p>{reasons.join('；')}</p><button type="button" className="btn" onClick={()=>setOpen(open===q.id?undefined:q.id)}>查看题干 {q.id}</button>{open===q.id&&<Preview question={q} autoHeight/>}</article>)}</details>}
      {result.items.length>0 && <div className="taxonomy-submit"><p>为勾选的题目追加「{term.name}」。题目与答案的审阅状态均保持原值。</p>
        <Button className="primary" disabled={busy||!selected.length} onClick={()=>void apply()}>安全批量补标（{selected.length}）</Button></div>}
    </>}
  </section>;
}
