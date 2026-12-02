import {useEffect, useState} from 'react';
import {commands, onQuestionsChanged} from '../../service';
import type {TaxonomyTerm, TermKind} from '../../shared/types';

export const kindNames: Record<TermKind,string> = {
  domain:'领域', topic:'大知识点', subtopic:'细考点', method_group:'方法分组', method:'解题方法',
};
export const parentKinds: Partial<Record<TermKind,TermKind>> = {topic:'domain', subtopic:'topic', method:'method_group'};
export function description(t: TaxonomyTerm) {
  return [t.kind==='method' ? (t.weight_tier==='weak'?'弱方法':'强方法') : kindNames[t.kind],
    t.curriculum_tier && (t.curriculum_tier==='core'?'核心':'拓展')].filter(Boolean).join(' · ');
}
export function enabled(t: TaxonomyTerm, terms: TaxonomyTerm[]): boolean {
  if (!t.active) return false;
  if (!t.parent_id) return true;
  const parent = terms.find(p=>p.id===t.parent_id);
  return !!parent && enabled(parent,terms);
}
export function matches(t: TaxonomyTerm, q: string) {
  return [t.name,t.id,...t.aliases,...t.former_names].some(s=>s.toLowerCase().includes(q.trim().toLowerCase()));
}
export function useTerms() {
  const [terms,setTerms] = useState<TaxonomyTerm[]>([]);
  const [error,setError] = useState('');
  const [version,refresh] = useState(0);
  useEffect(()=>onQuestionsChanged(e=>{if(e.taxonomy)refresh(i=>i+1);}),[]);
  useEffect(()=>{
    const c=new AbortController();
    commands.taxonomy_list({},c.signal).then(result=>{setTerms(result);setError('');},e=>{
      if(!c.signal.aborted)setError(e.message);
    });
    return ()=>c.abort();
  },[version]);
  return {terms,error,retry:()=>refresh(i=>i+1)};
}
