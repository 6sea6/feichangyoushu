import {CurriculumWorkspace} from '../curriculum/CurriculumWorkspace';
import '../curriculum/curriculum.css';
import {useState} from 'react';
import type {TaxonomyTerm,TermKind} from '../../shared/types';
import {Button} from '../../shared/ui';
import {description,enabled,kindNames,matches,parentKinds,useTerms} from './terms';
import {TermForm} from './TermForm';
import {ReverseLookup} from './ReverseLookup';
import './taxonomy.css';

export function TaxonomyWorkspace(){return <><CurriculumWorkspace/><details><summary>兼容区：原知识点与方法词表</summary><LegacyTaxonomyWorkspace/></details></>;}

function LegacyTaxonomyWorkspace() {
  const {terms,error,retry}=useTerms();
  const [query,search]=useState(''),[selection,select]=useState(''),[tab,setTab]=useState<'knowledge'|'methods'>('knowledge');
  const [form,setForm]=useState<{term:TaxonomyTerm;creating:boolean}>();
  const selected=terms.find(t=>t.id===selection);
  const children=(id:string)=>terms.filter(t=>t.parent_id===id);
  const status=(t:TaxonomyTerm)=>!t.active?'停用':enabled(t,terms)?'启用':'父级已停用';
  function create(){
    const kind:TermKind=tab==='methods'?'method':selected?.kind==='domain'?'topic':'subtopic';
    const parent=selected && selected.kind===parentKinds[kind]?selected.id:terms.find(t=>t.kind===parentKinds[kind])?.id??null;
    setForm({creating:true,term:{id:'local-'+crypto.randomUUID(),kind,name:'',parent_id:parent,aliases:[],former_names:[],
      weight_tier:kind==='method'?'strong':null,curriculum_tier:kind==='topic'?null:'core',active:true,action_spec:null,textbook_refs:{}}});
  }
  const row=(t:TaxonomyTerm)=><button key={t.id} type="button" className="taxonomy-row" aria-pressed={t.id===selection} onClick={()=>select(t.id)}>
    <span>{t.name}</span><small>{description(t)} · {status(t)}</small></button>;
  function tree(t:TaxonomyTerm,showAll:boolean):React.ReactNode {
    const match=showAll||matches(t,query);
    const nodes=children(t.id);
    if(!nodes.length)return match?row(t):null;
    const branches=nodes.map(child=>({child,node:tree(child,match)})).filter(x=>x.node);
    if(!match&&!branches.length)return null;
    return <details key={t.id+query} open={query?true:undefined}><summary>{t.name}</summary>
      <div className="taxonomy-branch">{row(t)}
        {t.kind==='method_group'?(['strong','weak'] as const).map(weight=>{
          const group=branches.filter(x=>x.child.weight_tier===weight);
          return group.length>0 && <div key={weight}><h4>{weight==='strong'?'强方法':'弱方法'}</h4>{group.map(x=>x.node)}</div>;
        }):branches.map(x=>x.node)}</div></details>;
  }
  const roots=terms.filter(t=>t.kind===(tab==='methods'?'method_group':'domain')).map(t=>tree(t,false)).filter(Boolean);
  return <section className="taxonomy-page"><header><h1>词表与补标</h1><Button className="primary" onClick={create}>新建词条</Button></header>
    {error && <p role="alert">{error} <Button onClick={retry}>重试</Button></p>}
    <div className="taxonomy-columns"><aside className="taxonomy-tree">
      <div className="term-tabs">{(['knowledge','methods'] as const).map(k=><button key={k} aria-pressed={k===tab} onClick={()=>{setTab(k);select('');}}>{k==='knowledge'?'知识点':'解题方法'}</button>)}</div>
      <input aria-label="搜索词表" placeholder="搜索名称、别名或 ID" value={query} onChange={e=>search(e.target.value)}/>
      {roots.length?roots:<p>没有匹配的词条</p>}
    </aside><section className="taxonomy-detail">
      {selected?<><header><h2>{selected.name}</h2><Button onClick={()=>setForm({term:selected,creating:false})}>编辑词条</Button></header>
        <p>{description(selected)} · {status(selected)}</p>
        {selected.parent_id && <p>{kindNames[parentKinds[selected.kind]!]}　{terms.find(t=>t.id===selected.parent_id)?.name}</p>}
        {!!selected.aliases.length && <p>别名　{selected.aliases.join('、')}</p>}
        {enabled(selected,terms) && ['topic','subtopic','method'].includes(selected.kind) && <ReverseLookup key={selected.id} term={selected}/>}
      </>:<p>选择词条以查看详情或反查旧库。</p>}
    </section></div>
    {form && <TermForm initial={form.term} creating={form.creating} terms={terms} onClose={()=>setForm(undefined)}
      onSaved={t=>{setForm(undefined);select(t.id);setTab(t.kind.startsWith('method')?'methods':'knowledge');search(t.name);}}/>}
  </section>;
}
