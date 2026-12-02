import { useState } from 'react';

type StructureNode = {
  id:string;title:string;kind:string;status:'new'|'updated'|'renamed'|'unchanged'|'empty';
  before_title:string|null;before:number;after:number;
  sources:{title:string;before:number;after:number}[];children:StructureNode[];
};
export type ImportStructure = {
  roots:StructureNode[];counts:{new:number;reused:number;renamed:number;empty:number};
  before_questions:number;after_questions:number;
  moves:{before:string[];after:string[];questions:number}[];
};
const labels={new:'新增目录',updated:'沿用目录',renamed:'名称更新',unchanged:'未变化',empty:'导入后为空'};
function Count({before,after}:{before:number;after:number}){
  return <span className="import-structure-count">{before===after?`${after} 题（不变）`: <><span>{before}</span><span aria-hidden="true"> → </span><strong>{after}</strong> 题</>}</span>;
}
function Branch({node,depth,mode}:{node:StructureNode;depth:number;mode:'default'|'open'|'closed'}){
  const children=node.children.length===1&&node.children[0].kind==='source'?node.children[0].children:node.children;
  const row=<><span className="import-structure-title">{node.status==='renamed'&&<><del>{node.before_title}</del><span> → </span></>}{node.title}</span><span className={`import-structure-status ${node.status}`}>{labels[node.status]}</span><Count before={node.before} after={node.after}/></>;
  const sources=(node.kind==='lesson'||node.kind==='topic')&&!node.children.some(child=>child.kind==='source')&&node.sources.length>1&&<div className="import-structure-sources">资料来源：{node.sources.map((source,i)=><span key={i}>{source.title} <Count before={source.before} after={source.after}/></span>)}</div>;
  return children.length?<details className="import-structure-branch" open={mode==='open'||mode==='default'&&depth<3}><summary><span className="import-structure-caret" aria-hidden="true">▸</span>{row}</summary>{sources}<div className="import-structure-children">{children.map(child=><Branch key={child.id} node={child} depth={depth+1} mode={mode}/>)}</div></details>:<div className="import-structure-leaf"><div className="import-structure-row">{row}</div>{sources}</div>;
}
export default function ImportStructurePreview({value}:{value:ImportStructure}){
  const [mode,setMode]=useState<'default'|'open'|'closed'>('default');
  const moved=value.moves.reduce((sum,move)=>sum+move.questions,0);
  return <section className="panel import-structure" aria-label="目录结构变化">
    <div className="import-structure-heading"><div><h3>目录结构变化</h3><p>导入前 {value.before_questions} 题 → 导入后 {value.after_questions} 题</p></div><div className="import-structure-actions"><button type="button" onClick={()=>setMode('open')}>展开全部</button><button type="button" onClick={()=>setMode('closed')}>收起全部</button></div></div>
    <div className="import-structure-legend"><span>新增目录 <b>{value.counts.new}</b></span><span>沿用目录 <b>{value.counts.reused}</b></span>{value.counts.renamed>0&&<span>名称更新 <b>{value.counts.renamed}</b></span>}{value.counts.empty>0&&<span>导入后为空 <b>{value.counts.empty}</b></span>}</div>
    <p className="import-structure-note">仅列出本包涉及的目录；题数包含该目录已有题目。预览期间不修改题库。</p>
    <div className="import-structure-tree" key={mode}>{value.roots.map(node=><Branch key={node.id} node={node} depth={0} mode={mode}/>)}</div>
    {moved>0&&<details className="import-structure-moves"><summary>查看题目归属调整（{moved} 题）</summary><ul>{value.moves.map((move,i)=><li key={i}><b>{move.questions} 题</b><div>原位置：{move.before.join(' › ')}</div><div>导入后：{move.after.join(' › ')}</div></li>)}</ul></details>}
  </section>;
}
