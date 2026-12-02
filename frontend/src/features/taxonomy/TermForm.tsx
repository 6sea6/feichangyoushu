import {useState} from 'react';
import {flushSync} from 'react-dom';
import {Modal} from '../../Modal';
import {Button,Field} from '../../shared/ui';
import {useSaveOperation} from '../../draftSave';
import {coordinateUnsaved,useUnsavedChanges} from '../../unsavedChanges';
import {commands} from '../../service';
import type {TaxonomyTerm,TermKind} from '../../shared/types';
import {kindNames,parentKinds} from './terms';
export function TermForm({initial,creating,terms,onClose,onSaved}:{initial:TaxonomyTerm;creating:boolean;terms:TaxonomyTerm[];onClose:()=>void;onSaved:(t:TaxonomyTerm)=>void}) {
  const [d,set]=useState(initial),[aliases,setAliases]=useState(initial.aliases.join('，')),[error,setError]=useState('');
  const patch=(value:Partial<TaxonomyTerm>)=>set(t=>({...t,...value}));
  const changeKind=(kind:TermKind)=>patch({kind,parent_id:terms.find(p=>p.kind===parentKinds[kind])?.id??null,
    weight_tier:kind==='method'?'strong':null,curriculum_tier:kind==='method'||kind==='subtopic'?'core':null});
  const op=useSaveOperation(async()=>{
    const term={...d,name:d.name.trim(),aliases:[...new Set(aliases.split(/[，、,\n]/).map(s=>s.trim()).filter(Boolean))]};
    try {
      if (!term.name) throw Error('请填写词条名称');
      if (creating) await commands.taxonomy_create({term}); else await commands.taxonomy_update({termId:initial.id,term});
      if(op.alive.current)flushSync(()=>onSaved(term));
      return true;
    }catch(e){if(op.alive.current)setError((e as Error).message);return false;}
  });
  useUnsavedChanges('taxonomy-form',JSON.stringify(d)!==JSON.stringify(initial)||aliases!==initial.aliases.join('，'),op.save,onClose,()=>op.pending.current);
  return <Modal title={creating?'新建词条':'编辑词条'} closable={!op.saving} onClose={()=>void coordinateUnsaved(onClose,k=>k==='taxonomy-form')}>
    <form onSubmit={e=>{e.preventDefault();void op.save();}}><fieldset className="taxonomy-form" disabled={op.saving}>
      <Field label="词条类型"><select aria-label="词条类型" value={d.kind} disabled={!creating} onChange={e=>changeKind(e.target.value as TermKind)}>
        {Object.entries(kindNames).map(([k,v])=><option key={k} value={k}>{v}</option>)}</select></Field>
      <Field label="名称"><input data-autofocus required maxLength={100} value={d.name} onChange={e=>patch({name:e.target.value})}/></Field>
      {parentKinds[d.kind] && <Field label={kindNames[parentKinds[d.kind]!]}>
        <select aria-label={kindNames[parentKinds[d.kind]!]} required value={d.parent_id??''} onChange={e=>patch({parent_id:e.target.value})}><option value="" disabled>选择父级</option>
        {terms.filter(t=>t.kind===parentKinds[d.kind]).map(t=><option key={t.id} value={t.id}>{t.name}{!t.active?'（停用）':''}</option>)}</select></Field>}
      <Field label="别名" hint="多个别名用逗号或顿号分隔"><input value={aliases} onChange={e=>setAliases(e.target.value)}/></Field>
      {d.curriculum_tier && <Field label="课程分级"><select aria-label="课程分级" value={d.curriculum_tier} onChange={e=>patch({curriculum_tier:e.target.value as 'core'|'extension'})}>
        <option value="core">核心</option><option value="extension">拓展</option></select></Field>}
      {d.kind==='method' && <Field label="方法权重"><select aria-label="方法权重" value={d.weight_tier??'strong'} onChange={e=>patch({weight_tier:e.target.value as 'strong'|'weak'})}>
        <option value="strong">强方法</option><option value="weak">弱方法</option></select></Field>}
      <label><input type="checkbox" checked={d.active} onChange={e=>patch({active:e.target.checked})}/> 启用词条</label>
      {error && <p role="alert">{error}</p>}<Button type="submit" className="primary" disabled={op.saving}>保存词条</Button>
    </fieldset></form></Modal>;
}
