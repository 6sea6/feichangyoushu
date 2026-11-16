import WindowTopbar from './WindowTopbar';
import ImportStructurePreview, { type ImportStructure } from './ImportStructurePreview';
import DesktopTasks from './DesktopTasks';
import {useUnsavedChanges,coordinateUnsaved,subscribeObjectSwitch}from './unsavedChanges';
import {useSaveOperation,mergeAcknowledged}from './draftSave';
import { onQuestionsChanged,onWorkspaceReplaced,api, getQuestionsBatch, libraryExport, backupCreate, backupRestorePreviewOpen, contentPreviewOpen, contentTemplateExport, exportFile, savedExportFiles, isDesktop, onTaskProgress, type DesktopTask, type ExportFormat } from './service';
import { displayAssetHtml } from './displayAssets';
import { continuousQuestionHtml, continuousPreviewCss, fitTextOptions, fitPreviewFigures, normalizePreviewMathHtml } from './continuousPreview';
import { createCatalogCache } from './catalogCache';
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, BookOpen, Check, CheckCheck, ChevronLeft, ChevronRight, ClipboardList, Download, FileUp, FolderOpen, Leaf, ListChecks, LoaderCircle, Plus, RefreshCw, Save, Search, Settings, ShieldCheck, Trash2, X } from 'lucide-react';

import type { PreviewQuestion } from './continuousPreview';
type Question = Omit<PreviewQuestion, 'pages'> & {transcription_status?:string;transcription_warnings?:string[];source_pages?:{id:string;html:string}[];id:number;source_key?:string;plain_text?:string;stem_html:string;pages?:{id:string;html:string}[];group:string;chapter:string;lesson:string;knowledge:string[];methods:string[];difficulty:number;answer_html?:string;latex?:string;notes?:string;reviewed?:boolean;answer_reviewed?:boolean;revision?:number;recommendation_reason?:string;recommendation_group?:string;source_image?:string;source_page_image?:string;needs_image_review?:boolean;ocr_text?:string};
type Meta = {question_types:string[];groups:string[];chapters:string[];lessons:string[];knowledge:string[];methods:string[];counts?:Record<string,number>;workspace_warnings?:{code:string;message:string}[]};
type BasketItem = {question_id:number;score:number;answer_space:number};
type PaperSettings = {default_score:number;answer_space:number;space_mode?:'auto'|'manual';answer_placeholder?:boolean};
type Basket = {id:number;name:string;question_ids:number[];items?:BasketItem[];settings?:PaperSettings};
type Mistake = {id:number;question_id:number;cause:string;notes:string;status:string;review_records?:{note:string;status:string;created_at?:string;date?:string}[];question?:Question};
type View='library'|'basket'|'mistakes'|'import'|'content'|'settings';
const QUESTION_PAGE_SIZE=16;
const emptyMeta:Meta={question_types:['选择题','填空题','解答题','综合题','待判断'],groups:[],chapters:[],lessons:[],knowledge:[],methods:[]};
const cx=(...v:(string|false|undefined)[])=>v.filter(Boolean).join(' ');
const list=<T,>(v:unknown):T[]=>Array.isArray(v)?v as T[]:((v as {items?:T[]})?.items||[]);
const json=(method:string,body:unknown):RequestInit=>({method,body:JSON.stringify(body)});
async function downloadTemplate(ids:number[]|undefined,toast:(m:string,e?:boolean)=>void){try{if(isDesktop()){if(!await contentTemplateExport(ids||[]))return;}else{const data=await api<unknown>('/content/template'+(ids?'?question_ids='+ids.join(','):''));const url=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:'application/json;charset=utf-8'}));const a=document.createElement('a');a.href=url;a.download='math-bank-content-template.json';document.body.append(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(url),1000);}toast('填写模板已导出，请按项目 AI 填写说明处理');}catch(e){toast((e as Error).message,true);}}
const AUTO_PREVIEW_CSS = `
:host{display:block;width:100%;container-type:inline-size;color-scheme:light;overflow:hidden}
${continuousPreviewCss.replace(/@media\(/g, '@container(')}
.slide-head{display:none!important}
.source-page{display:flow-root}
.figure-group{float:right;max-width:340px!important;margin:0 0 12px 20px}
.figure-group img,.figure-group svg{max-width:320px!important;max-height:240px!important;width:auto!important;height:auto!important;object-fit:contain}
.source-panel{clear:both;max-width:100%}
.source-panel .figure-group{float:none;max-width:100%!important;margin:0}
.source-panel img,.source-panel .figure-group img,.source-panel .figure-group svg{max-width:100%!important;max-height:none!important;height:auto!important}
.options{grid-template-columns:repeat(4,minmax(0,1fr))!important}
.options.cols2{grid-template-columns:repeat(2,minmax(0,1fr))!important}
.options.cols1{grid-template-columns:1fr!important}
@container(max-width:700px){
  .options,.options.cols4{grid-template-columns:repeat(2,minmax(0,1fr))!important}
  .figure-group{float:none;margin:8px 0;max-width:100%!important}
  .figure-group img,.figure-group svg{max-width:min(320px,100%)!important}
}
@container(max-width:420px){.options,.options.cols4,.options.cols2{grid-template-columns:1fr!important}}
.preview-body{font:15px/1.85 "Microsoft YaHei",sans-serif;margin:0;padding:12px;color:#263c35;overflow-wrap:anywhere;box-sizing:border-box}
.preview-body.flush-top{padding-top:0}
.preview-body.flush-bottom{padding-bottom:0}
.preview-body::after{content:"";display:block;clear:both}
img{max-width:100%;height:auto}
table{border-collapse:collapse;max-width:100%}
td,th{padding:6px;border:1px solid #d8e2dc}
p{margin:0 0 9px}
svg{max-width:100%;height:auto}
a{color:#176b54}
.fraction{display:inline-flex;vertical-align:middle;flex-direction:column;line-height:1.1;text-align:center}
.fraction>span:first-child{border-bottom:1.5px solid;padding-bottom:3px}
.fraction>span:last-child{padding-top:3px}
.blank{display:inline-block;min-width:3em;border-bottom:1.5px solid #222;height:1em;vertical-align:baseline}
.options,.subitems{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px 16px;margin:10px 0;padding:0;list-style:none;align-items:baseline}
.options.cols4,.graphic-label-row{grid-template-columns:repeat(4,minmax(0,1fr))}
.options.cols1,.subitems.cols1{grid-template-columns:1fr}
.math-item{display:flex;align-items:baseline;gap:8px;min-width:0}
.item-label{flex:0 0 auto}
.math-body{min-width:0}
.figure-group{display:inline-block;max-width:100%;vertical-align:top;padding:6px}
.figure-caption{text-align:center;font-size:13px}
.subq{margin-left:18px}
i,em,math{font-family:'Times New Roman',serif}
.qtext{position:static;max-width:100%;width:auto;font-size:inherit}
mtable[columnalign="left"]>mtr>mtd,mtd[columnalign="left"]{text-align:-webkit-left;text-align:left}
mtable[columnalign="right"]>mtr>mtd,mtd[columnalign="right"]{text-align:-webkit-right;text-align:right}
`;

let autoPreviewSheet: CSSStyleSheet | null | undefined;
function getAutoPreviewSheet(): CSSStyleSheet | null {
  if (autoPreviewSheet !== undefined) return autoPreviewSheet;
  try {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(AUTO_PREVIEW_CSS);
    autoPreviewSheet = sheet;
  } catch {
    autoPreviewSheet = null;
  }
  return autoPreviewSheet;
}

function ShadowAutoPreview({ html, title, flushTop = false, flushBottom = false }: { html: string; title: string; flushTop?: boolean; flushBottom?: boolean }) {
  const hostRef = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const lastHtmlRef = useRef<string>('');
  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let shadow = host.shadowRoot;
    if (!shadow) {
      shadow = host.attachShadow({ mode: 'open' });
      const sheet = getAutoPreviewSheet();
      if (sheet && 'adoptedStyleSheets' in shadow) {
        try {
          shadow.adoptedStyleSheets = [sheet];
        } catch {
          const style = document.createElement('style');
          style.textContent = AUTO_PREVIEW_CSS;
          shadow.append(style);
        }
      } else {
        const style = document.createElement('style');
        style.textContent = AUTO_PREVIEW_CSS;
        shadow.append(style);
      }
      const body = document.createElement('div');
      shadow.append(body);
      bodyRef.current = body;
      lastHtmlRef.current = '';
    } else if (!bodyRef.current) {
      bodyRef.current = shadow.querySelector<HTMLDivElement>('.preview-body');
      if (!bodyRef.current) {
        const body = document.createElement('div');
        shadow.append(body);
        bodyRef.current = body;
      }
    }
    const body = bodyRef.current!;
    body.className = cx('preview-body', flushTop && 'flush-top', flushBottom && 'flush-bottom');
    if (lastHtmlRef.current !== html) {
      body.innerHTML = html;
      lastHtmlRef.current = html;
    }
    const runFit = () => {
      if (!shadow) return;
      fitPreviewFigures(shadow);
      fitTextOptions(shadow);
    };
    runFit();
    const cleanups: (() => void)[] = [];
    shadow.querySelectorAll('img').forEach(img => {
      if (!img.complete) {
        const onLoad = () => runFit();
        img.addEventListener('load', onLoad, { once: true });
        cleanups.push(() => img.removeEventListener('load', onLoad));
      }
    });
    let lastWidth = host.getBoundingClientRect().width;
    const observer = new ResizeObserver(entries => {
      const width = entries[0]?.contentRect.width ?? host.getBoundingClientRect().width;
      if (Math.abs(width - lastWidth) > 0.5) {
        lastWidth = width;
        runFit();
      }
    });
    observer.observe(host);
    return () => {
      observer.disconnect();
      cleanups.forEach(fn => fn());
    };
  }, [html, flushTop, flushBottom]);
  return (
    <div className="preview-container">
      <div
        ref={hostRef}
        className="preview preview-shadow-host"
        role="region"
        aria-label={title}
        style={{ containerType: 'inline-size', minHeight: flushBottom ? 0 : 80 }}
      />
    </div>
  );
}

function Preview({html,assetPreviewId,height=140,title='题目预览',autoHeight=false,flushTop=false,flushBottom=false}:{html?:string;assetPreviewId?:string;height?:number;title?:string;autoHeight?:boolean;flushTop?:boolean;flushBottom?:boolean}){
  const displayedHtml=displayAssetHtml(normalizePreviewMathHtml(html||'<p style="color:#87968e">暂无内容</p>'),assetPreviewId);
  if (autoHeight) {
    return <ShadowAutoPreview html={displayedHtml} title={title} flushTop={flushTop} flushBottom={flushBottom}/>;
  }
  const base=location.origin+'/';
  const doc=`<!doctype html><html><head><meta charset="utf-8"><base href="${base}"><style>html{color-scheme:light}body{font:15px/1.85 "Microsoft YaHei",sans-serif;margin:0;padding:${flushTop?'0':'12px'} 12px ${flushBottom?'0':'12px'};color:#263c35;overflow-wrap:anywhere}img{max-width:100%;height:auto}table{border-collapse:collapse;max-width:100%}td,th{padding:6px;border:1px solid #d8e2dc}p{margin:0 0 9px}svg{max-width:100%;height:auto}a{color:#176b54}.fraction{display:inline-flex;vertical-align:middle;flex-direction:column;line-height:1.1;text-align:center}.fraction>span:first-child{border-bottom:1.5px solid;padding-bottom:3px}.fraction>span:last-child{padding-top:3px}.blank{display:inline-block;min-width:3em;border-bottom:1.5px solid #222;height:1em;vertical-align:baseline}.options,.subitems{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px 16px;margin:10px 0;padding:0;list-style:none;align-items:baseline}.options.cols4,.graphic-label-row{grid-template-columns:repeat(4,minmax(0,1fr))}.options.cols1,.subitems.cols1{grid-template-columns:1fr}.math-item{display:flex;align-items:baseline;gap:8px;min-width:0}.item-label{flex:0 0 auto}.math-body{min-width:0}.figure-group{display:inline-block;max-width:100%;vertical-align:top;padding:6px}.figure-caption{text-align:center;font-size:13px}.subq{margin-left:18px}i,em,math{font-family:'Times New Roman',serif}.slide-head{display:flex;align-items:baseline;gap:16px;margin-bottom:12px}.slide-title{font-size:17px;font-weight:600}.lesson-label{font-size:12px;color:#7a8b81}.qtext{position:static;max-width:100%;width:auto;font-size:inherit}mtable[columnalign="left"]>mtr>mtd,mtd[columnalign="left"]{text-align:-webkit-left;text-align:left}mtable[columnalign="right"]>mtr>mtd,mtd[columnalign="right"]{text-align:-webkit-right;text-align:right}</style></head><body>${displayedHtml}</body></html>`;
  return <div className="preview-container"><iframe className="preview" title={title} srcDoc={doc} style={{height}}/></div>;
}
function Button({children,onClick,className='',disabled=false,type='button'}:{children:ReactNode;onClick?:()=>void;className?:string;disabled?:boolean;type?:'button'|'submit'}){return <button type={type} className={'btn '+className} onClick={onClick} disabled={disabled}>{children}</button>;}
function Empty({title,detail,icon=<BookOpen size={30}/>}:{title:string;detail:string;icon?:ReactNode}){return <div className="empty">{icon}<h3>{title}</h3><p>{detail}</p></div>;}
function Modal({title,children,onClose,wide=false}:{title:string;children:ReactNode;onClose:()=>void;wide?:boolean}){useEffect(()=>{const escape=(e:KeyboardEvent)=>{if(e.key==='Escape')onClose();};document.addEventListener('keydown',escape);const old=document.body.style.overflow;document.body.style.overflow='hidden';return()=>{document.removeEventListener('keydown',escape);document.body.style.overflow=old;};},[onClose]);return <div className="modal-backdrop" onMouseDown={e=>{if(e.target===e.currentTarget)onClose();}}><section className={cx('modal',wide&&'wide')} role="dialog" aria-modal="true" aria-label={title}><div className="modal-head"><h2>{title}</h2><button className="icon-btn" aria-label="关闭" onClick={onClose}><X/></button></div>{children}</section></div>;}
function Field({label,children,hint}:{label:string;children:ReactNode;hint?:string}){return <label className="field"><span>{label}</span>{children}{hint&&<small>{hint}</small>}</label>;}
function Select({value,onChange,options,placeholder}:{value:string;onChange:(v:string)=>void;options:string[];placeholder:string}){return <select aria-label={placeholder} value={value} onChange={e=>onChange(e.target.value)}><option value="">{placeholder}</option>{options.filter(Boolean).map(v=><option key={v} value={v}>{v}</option>)}</select>;}
function Tags({values}:{values?:string[]}){return <span className="tags">{(values||[]).map((v,i)=><span className="tag" key={v+i}>{v}</span>)}</span>;}
function date(value?:string){if(!value)return '刚刚';const d=new Date(value);return Number.isNaN(+d)?value:d.toLocaleString('zh-CN',{month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit'});}
const difficultyName=(v:number)=>({1:'基础',2:'较易',3:'中等',4:'提高',5:'综合'}[v]||'未标注');

function QuestionCardHeader({question,selection,source,onOpen}:{question:Question;selection:ReactNode;source:string;onOpen:()=>void}){
 return <div className="question-card-top">{selection}<span className="question-id">NO. {String(question.id).padStart(4,'0')}</span><span className="question-source" title={source}>{source}</span><div className="question-card-actions">{question.reviewed&&<span className="reviewed"><Check size={12}/> 已核对</span>}<span className={cx('difficulty',question.difficulty>=4&&'hard')}>{difficultyName(question.difficulty)}</span><button className="question-open" onClick={onOpen}>查看题目 <ArrowRight size={14}/></button></div></div>;
}

function ObjectSwitchDialog(){
 const [request,setRequest]=useState<Parameters<Parameters<typeof subscribeObjectSwitch>[0]>[0]>(null);
 useEffect(()=>subscribeObjectSwitch(setRequest),[]);
 if(!request)return null;
 return <Modal title="处理未保存修改" onClose={()=>{if(!request.busy)request.choose('cancel');}}><p>{request.message}</p><div className="modal-actions"><Button disabled={request.busy} onClick={()=>request.choose('cancel')}>取消切换</Button><Button disabled={request.busy} onClick={()=>request.choose('discard')}>放弃修改并继续</Button><Button className="primary" disabled={request.busy} onClick={()=>request.choose('save')}>保存并继续</Button></div></Modal>;
}
export default function App(){
 const [generation,setGeneration]=useState(0);
 useEffect(()=>onWorkspaceReplaced(()=>setGeneration(value=>value+1)),[]);
 return <><WorkspaceApp key={generation} restored={generation>0}/><ObjectSwitchDialog/></>;
}
 function WorkspaceApp({restored}:{restored:boolean}){
 const [libraryMounted,setLibraryMounted]=useState(!restored);
 const [view,setView]=useState<View>(restored?'settings':'library');const [mistakesMounted,setMistakesMounted]=useState(false);const [detailGeneration,setDetailGeneration]=useState(0);const openRun=useRef(0);const [basketMounted,setBasketMounted]=useState(false);const [basketGeneration,setBasketGeneration]=useState(0);const [basketCount,setBasketCount]=useState(0);const [sidebarCollapsed,setSidebarCollapsed]=useState(false);const [meta,setMeta]=useState<Meta>(emptyMeta);const [selected,setSelected]=useState<number[]>(()=>{if(restored)return [];try{return JSON.parse(localStorage.getItem('qinghe-selection')||'[]');}catch{return [];}});const [detail,setDetail]=useState<Question|null>(null);const [notice,setNotice]=useState<{text:string;error:boolean}|null>(restored?{text:'备份恢复完成',error:false}:null);const [refresh,setRefresh]=useState(0);const [connected,setConnected]=useState(false);
 const catalogCache=useMemo(()=>createCatalogCache<Catalog,Question>(()=>api<Catalog>('/catalog'),id=>api<Question>('/questions/'+id),ids=>getQuestionsBatch<Question>(ids)),[]);
 useEffect(()=>{if(view==='library')setLibraryMounted(true);if(view==='basket')setBasketMounted(true);if(view==='mistakes')setMistakesMounted(true);},[view]);
 const toast=useCallback((text:string,error=false)=>setNotice({text,error}),[]);const reload=useCallback(()=>setRefresh(n=>n+1),[]);
 useEffect(()=>onQuestionsChanged(change=>{catalogCache.invalidateCatalog();catalogCache.invalidateQuestions(change.ids);reload();}),[catalogCache,reload]);
 useEffect(()=>{if(!connected)return;let cancelled=false;const prefetch=()=>{if(!cancelled)void catalogCache.catalog().catch(()=>{});};const win=window as Window&{requestIdleCallback?:(cb:()=>void,opts?:{timeout:number})=>number;cancelIdleCallback?:(id:number)=>void};if(typeof win.requestIdleCallback==='function'){const handle=win.requestIdleCallback(prefetch,{timeout:800});return()=>{cancelled=true;win.cancelIdleCallback?.(handle);};}const timer=setTimeout(prefetch,120);return()=>{cancelled=true;clearTimeout(timer);};},[connected,catalogCache]);
 useEffect(()=>()=>{openRun.current++;},[]);
 const updateMistakeCount=useCallback((count:number)=>setMeta(m=>({...m,counts:{...m.counts,mistakes:count}})),[]);
 useEffect(()=>{api<Meta>('/meta').then(m=>{setMeta({...emptyMeta,...m});setConnected(true);}).catch(e=>{setConnected(false);toast(e.message,true);});},[refresh,toast]);
 useEffect(()=>{try{localStorage.setItem('qinghe-selection',JSON.stringify(selected));}catch{/* Selections still work for this session. */}},[selected]);useEffect(()=>{if(!notice)return;const t=setTimeout(()=>setNotice(null),5000);return()=>clearTimeout(t);},[notice]);
 const navigate=(next:View)=>{void coordinateUnsaved(()=>setView(next),key=>key.startsWith('mistake:'));};
 const addToBasket=(id:number)=>{setSelected(s=>s.includes(id)?s:[...s,id]);toast('已加入题篮');};const buildMistakePaper=(ids:number[])=>{void coordinateUnsaved(()=>{setSelected(Array.from(new Set(ids)));setBasketGeneration(value=>value+1);setView('basket');toast('已按当前筛选准备错题卷，可继续编排并保存');},key=>key==='basket'||key.startsWith('mistake:'));};const toggle=(id:number)=>setSelected(s=>s.includes(id)?s.filter(x=>x!==id):[...s,id]);const open=(id:number)=>{const request=++openRun.current;void coordinateUnsaved(()=>{void api<Question>(`/questions/${id}`).then(question=>{if(request!==openRun.current)return;void coordinateUnsaved(()=>{if(request!==openRun.current)return;setDetailGeneration(value=>value+1);setDetail(question);},key=>key==='editor');}).catch(e=>{if(request===openRun.current)toast((e as Error).message,true);});},key=>key==='editor');};
 const nav:{id:View;title:string;icon:ReactNode;subtitle?:string}[]=[{id:'library',title:'我的题库',icon:<BookOpen size={20}/>},{id:'basket',title:'组卷题篮',icon:<ClipboardList size={20}/>},{id:'mistakes',title:'错题本',icon:<ListChecks size={20}/>},{id:'import',title:'资料导入',icon:<FileUp size={20}/>},{id:'settings',title:'设置与备份',icon:<Settings size={20}/>}];
 return <div className={cx("app",sidebarCollapsed&&"sidebar-collapsed",(view==='library'||view==='basket'||view==='mistakes')&&"compact-workspace")}><aside className="sidebar"><button className="sidebar-toggle" aria-label={sidebarCollapsed?"展开侧栏":"折叠侧栏"} onClick={()=>setSidebarCollapsed(v=>!v)}>{sidebarCollapsed?<ChevronRight size={18}/>:<ChevronLeft size={18}/>}</button><a className="brand" href="#" onClick={e=>{e.preventDefault();navigate('library');}}><span className="brand-icon"><Leaf size={26}/></span><span>斐常有数<small>数学教学工作台</small></span></a><div className="workspace-label">我的工作空间</div><nav>{nav.map(n=><button key={n.id} aria-label={n.title} title={n.title} className={cx('nav-item',view===n.id&&'active')} onClick={()=>navigate(n.id)}>{n.icon}<span>{n.title}</span>{n.id==='basket'&&<b>{basketMounted?basketCount:selected.length}</b>}{n.id==='mistakes'&&<b>{meta.counts?.mistakes??0}</b>}</button>)}</nav><div className="sidebar-footer"><span className={cx('dot',connected&&'online')}/>{connected?'本地工作区已连接':'等待工作区连接'}<small>斐常有数 · 1.0</small></div></aside><div className="main"><WindowTopbar page={nav.find(n=>n.id===view)?.title||'内容填写'} onError={toast}/><main className="content">
 {meta.workspace_warnings?.map((warning,index)=><div className="error-panel" role="alert" key={`${warning.code}:${index}`}>{warning.message}</div>)}
 {(view==='library'||libraryMounted)&&<div hidden={view!=='library'}><Library visible={view==='library'} meta={meta} refresh={refresh} cache={catalogCache} selected={selected} toggle={toggle} open={open} toast={toast} onImport={()=>navigate('import')} append={ids=>{setSelected(current=>Array.from(new Set([...current,...ids])));toast('已追加到题篮');}}/></div>}
 {(view==='basket'||basketMounted)&&<div hidden={view!=='basket'}><Baskets key={basketGeneration} visible={view==='basket'} selected={selected} setSelected={setSelected} open={open} toast={toast} onCount={setBasketCount}/></div>}
 {(view==='mistakes'||mistakesMounted)&&<div hidden={view!=='mistakes'}><Mistakes visible={view==='mistakes'} open={open} toast={toast} refresh={refresh} onCount={updateMistakeCount} selected={selected} onAdd={addToBasket} onAddMany={ids=>{setSelected(current=>Array.from(new Set([...current,...ids])));toast('已将选中题目加入题篮');}} onBuild={buildMistakePaper}/></div>}
 {view==='import'&&<Imports toast={toast} onDone={reload}/>}
 {view==='content'&&<ContentWorkspace selected={selected} toast={toast} onDone={reload}/>}
 {view==='settings'&&<SettingsView toast={toast} onDone={reload}/>}
 </main><footer className="footer">每一道好题，都值得认真保存。<span>斐常有数 · 为数学课堂而设计</span></footer></div>{notice&&<div role="status" className={cx('toast',notice.error&&'error')}>{notice.error?<X size={17}/>:<CheckCheck size={18}/>}<span>{notice.text}</span><button onClick={()=>setNotice(null)} aria-label="关闭提示"><X size={15}/></button></div>}{detail&&<QuestionEditor key={detailGeneration} question={detail} selected={selected} onAdd={addToBasket} onOpen={open} onClose={()=>setDetail(null)} toast={toast} onMistakesChanged={reload} onSaved={q=>setDetail(q)}/>}<DesktopTasks navigate={navigate} toast={toast}/></div>;
}

type CatalogCacheHandle=ReturnType<typeof createCatalogCache<Catalog,Question>>;
function Library({meta,refresh,cache,selected,toggle,open,toast,onImport,append,visible}:{meta:Meta;refresh:number;cache:CatalogCacheHandle;selected:number[];toggle:(id:number)=>void;open:(id:number)=>void;toast:(m:string,e?:boolean)=>void;onImport:()=>void;append:(ids:number[])=>void;visible:boolean}){
 const [catalogMounted,setCatalogMounted]=useState(false);
 const [libraryView,setLibraryView]=useState<'questions'|'catalog'>('questions');const [q,setQ]=useState('');const [query,setQuery]=useState('');const [filters,setFilters]=useState<Record<string,string>>({question_type:'',chapter:'',lesson:'',knowledge:'',method:'',difficulty:''});const [page,setPage]=useState(1);const [pageInput,setPageInput]=useState('1');const [data,setData]=useState<{items:Question[];total:number;page:number;page_size:number}>({items:[],total:0,page:1,page_size:QUESTION_PAGE_SIZE});const [hydratedCount,setHydratedCount]=useState(4);const [loading,setLoading]=useState(true);const [error,setError]=useState('');
 useEffect(()=>{if(libraryView==='catalog')setCatalogMounted(true);},[libraryView]);
 useEffect(()=>{if(hydratedCount>=data.items.length)return;const frame=requestAnimationFrame(()=>setHydratedCount(c=>Math.min(data.items.length,c+4)));return()=>cancelAnimationFrame(frame);},[hydratedCount,data.items.length]);
 useEffect(()=>{if(q===query)return;const t=setTimeout(()=>{setQuery(q);setPage(1);},300);return()=>clearTimeout(t);},[q,query]);
 useEffect(()=>{const controller=new AbortController();setLoading(true);setError('');const params=new URLSearchParams(Object.fromEntries(Object.entries({q:query,page:String(page),page_size:String(QUESTION_PAGE_SIZE),...filters}).filter(([,value])=>value!==''))); api<typeof data>('/questions?'+params,{signal:controller.signal}).then(result=>{setHydratedCount(4);setData(result);const lastPage=Math.max(1,Math.ceil(result.total/result.page_size));if(page>lastPage)setPage(lastPage);}).catch(e=>{if(e.name!=='AbortError')setError(e.message);}).finally(()=>{if(!controller.signal.aborted)setLoading(false);});return()=>controller.abort();},[query,filters,page,refresh]);
 useEffect(()=>{setPageInput(String(page));},[page]);
 const totalPages=Math.max(1,Math.ceil(data.total/data.page_size));const jumpPage=()=>{const target=Number(pageInput);if(pageInput.trim()&&Number.isInteger(target)){const next=Math.min(totalPages,Math.max(1,target));setPage(next);setPageInput(String(next));}else setPageInput(String(page));};
 const filter=(key:string,value:string)=>{setFilters(f=>({...f,[key]:value}));setPage(1);};const active=Object.values(filters).filter(Boolean).length;
 return <><div className="page-heading workspace-heading"><h1>我的题库</h1><div className="inline-stats">共 <b>{meta.counts?.questions??meta.counts?.total??data.total}</b> 道</div><Button className="primary" onClick={onImport}><Plus size={17}/> 导入题目</Button></div>
 <div className="library-view-tabs" role="group" aria-label="题库视图"><button className={libraryView==='questions'?'active':''} onClick={()=>setLibraryView('questions')}>题目列表</button><button className={libraryView==='catalog'?'active':''} onClick={()=>setLibraryView('catalog')}>原资料目录</button></div>
 {(libraryView==='catalog'||catalogMounted)&&<div hidden={libraryView!=='catalog'}><SourceCatalog visible={visible&&libraryView==='catalog'} refresh={refresh} cache={cache} selected={selected} append={append} open={open} toast={toast}/></div>}
 {libraryView==='questions'&&visible&&<><section className="filter-panel compact-filters"><div className="primary-filters"><div className="search-input"><Search size={18}/><input aria-label="搜索题目" value={q} onChange={e=>setQ(e.target.value)} placeholder="搜索题号、题干或关键词"/>{q&&<button aria-label="清空搜索" onClick={()=>setQ('')}><X size={16}/></button>}</div><Select value={filters.question_type} onChange={v=>filter('question_type',v)} options={meta.question_types} placeholder="全部题型"/><Select value={filters.knowledge} onChange={v=>filter('knowledge',v)} options={meta.knowledge} placeholder="全部知识点"/><select aria-label="全部难度" value={filters.difficulty} onChange={e=>filter('difficulty',e.target.value)}><option value="">全部难度</option>{[1,2,3,4,5].map(n=><option key={n} value={n}>{n} · {difficultyName(n)}</option>)}</select><details className="more-filters"><summary>更多筛选{[filters.chapter,filters.lesson,filters.method].filter(Boolean).length>0&&' · 已启用'}</summary><div className="filter-row"><Select value={filters.chapter} onChange={v=>filter('chapter',v)} options={meta.chapters} placeholder="全部章节"/><Select value={filters.lesson} onChange={v=>filter('lesson',v)} options={meta.lessons} placeholder="全部课时"/><Select value={filters.method} onChange={v=>filter('method',v)} options={meta.methods} placeholder="全部方法"/></div></details>{active>0&&<button className="text-link" onClick={()=>{setFilters({question_type:'',chapter:'',lesson:'',knowledge:'',method:'',difficulty:''});setPage(1);}}>重置</button>}</div></section>
 <div className="list-heading"><h2>题目列表 <span>{data.total}</span></h2></div>{error?<div className="error-panel">{error}<Button onClick={()=>{toast('请检查工作区连接',true);setPage(1);}}>检查连接</Button></div>:loading?<div className="loading"><LoaderCircle className="spin"/> 正在加载题目…</div>:data.items.length===0?<Empty title={query||active?'没有找到匹配的题目':'开始建立你的题库'} detail={query||active?'试试更简短的关键词，或调整筛选条件。':'导入课程 ZIP 数据包，再标注知识点与答案。'}/>:<div className="question-grid">{data.items.map((question,index)=><article className={cx('question-card',selected.includes(question.id)&&'selected')} key={question.id}><QuestionCardHeader question={question} selection={<label className="checkbox"><input aria-label={`选中题目${question.id}`} type="checkbox" checked={selected.includes(question.id)} onChange={()=>toggle(question.id)}/><span/></label>} source={[question.group,question.chapter,question.lesson].filter(Boolean).join(' / ')||'待分类'} onOpen={()=>open(question.id)}/>{index<hydratedCount?<BasketQuestionPreview question={question} flushTop flushBottom/>:<div className="basket-question-preview" style={{minHeight:96}}/>}{question.knowledge?.length>0&&<div className="card-tags"><Tags values={question.knowledge}/></div>}</article>)}</div>}
 <div className="pagination"><span>{query||active?'筛选结果':'列表'}第 {data.total?(data.page-1)*data.page_size+1:0}–{data.total?(data.page-1)*data.page_size+data.items.length:0} 题 · 共 {data.total} 题</span><form className="page-controls" noValidate onSubmit={e=>{e.preventDefault();jumpPage();}}><button type="button" aria-label="上一页" disabled={page<=1||loading} onClick={()=>setPage(p=>p-1)}><ChevronLeft size={17}/></button><input aria-label="跳转页码" type="number" min="1" max={totalPages} step="1" value={pageInput} onChange={e=>setPageInput(e.target.value)} disabled={loading}/><span>/ {totalPages} 页</span><button className="page-jump" type="submit" disabled={loading}>跳转</button><button type="button" aria-label="下一页" disabled={page>=totalPages||loading} onClick={()=>setPage(p=>p+1)}><ChevronRight size={17}/></button></form></div></>}</>;
}

export function QuestionEditor({question,selected,onAdd,onClose,onSaved,toast,onOpen,onMistakesChanged}:{question:Question;selected:number[];onAdd:(id:number)=>void;onClose:()=>void;onSaved:(q:Question)=>void;toast:(m:string,e?:boolean)=>void;onOpen:(id:number)=>void;onMistakesChanged:()=>void}){
 const [baseline,setBaseline]=useState(question);const creating=baseline.id===0;const [draft,setDraft]=useState<Question>(question);const draftRef=useRef(draft);draftRef.current=draft;const baselineRef=useRef(baseline);baselineRef.current=baseline;const [tab,setTab]=useState<'preview'|'edit'|'answer'|'notes'>(creating?'edit':'preview');const [recommendations,setRecommendations]=useState<Question[]>([]);const [mistakeState,setMistakeState]=useState<'idle'|'adding'|'added'>('idle');
 const recommendationsLoadedForId=useRef<number|null>(null);
 useEffect(()=>{
  if(recommendationsLoadedForId.current!==null&&recommendationsLoadedForId.current!==question.id){
   recommendationsLoadedForId.current=null;
   setRecommendations([]);
  }
  if(tab!=='notes'||question.id<1||recommendationsLoadedForId.current===question.id)return;
  let cancelled=false;
  api<unknown>('/recommendations?question_id='+question.id)
   .then(v=>{if(!cancelled){recommendationsLoadedForId.current=question.id;setRecommendations(list<Question>(v));}})
   .catch(()=>{});
  return()=>{cancelled=true;};
 },[tab,question.id]);
 const update=<K extends keyof Question>(key:K,value:Question[K])=>setDraft(d=>({...d,[key]:value}));
 const operation=useSaveOperation(async()=>{
  const submitted=draftRef.current;const base=baselineRef.current;const creating=base.id===0;
  try{
   const patch=Object.fromEntries(Object.entries(submitted).filter(([key,value])=>JSON.stringify(value)!==JSON.stringify(base[key as keyof Question])));
   const result=await api<Question>(creating?'/questions':'/questions/'+base.id,json(creating?'POST':'PATCH',creating?patch:{...patch,expected_revision:base.revision}));
   if(!operation.alive.current)return false;
   setBaseline(result);setDraft(current=>mergeAcknowledged(submitted,current,result));onSaved(result);toast(creating?'题目已创建':'题目修改已保存');return true;
  }catch(e){if(operation.alive.current)toast((e as Error).message,true);return false;}
 });
 const {save,saving}=operation;
 const dirty=JSON.stringify(draft)!==JSON.stringify(baseline);useUnsavedChanges('editor',dirty,save,()=>setDraft(baselineRef.current),()=>operation.pending.current);
 const closeEditor=()=>{void coordinateUnsaved(onClose,key=>key==='editor');};
 const addMistake=async()=>{if(mistakeState!=='idle')return;setMistakeState('adding');try{await api('/mistakes',json('POST',{question_id:question.id}));setMistakeState('added');onMistakesChanged();toast('已加入错题本');}catch(e){setMistakeState('idle');toast((e as Error).message,true);}};
 return <Modal title={creating?"手工创建题目":"题目详情"} wide onClose={closeEditor}><div className="detail-header"><div><span className="eyebrow">QUESTION {String(question.id).padStart(4,'0')}</span><Tags values={draft.knowledge}/></div><div className="detail-buttons"><Button className="primary" disabled={creating||selected.includes(question.id)} onClick={()=>onAdd(question.id)}><ClipboardList size={16}/> {selected.includes(question.id)?'已入题篮':'加入题篮'}</Button><Button disabled={creating} onClick={()=>downloadTemplate([question.id],toast)}><Download size={16}/> 导出填写模板</Button><Button disabled={creating||mistakeState!=='idle'} onClick={addMistake}>{mistakeState==='adding'?<LoaderCircle size={16} className="spin"/>:<Plus size={16}/>} {mistakeState==='added'?'已加入错题本':mistakeState==='adding'?'正在加入…':'加入错题本'}</Button></div></div><div className="tabs">{([['preview','题目预览'],['edit','内容与分类'],['answer','答案与 LaTeX'],['notes','教学笔记']] as const).map(([id,name])=><button className={tab===id?'active':''} key={id} onClick={()=>setTab(id)}>{name}</button>)}</div>
 {tab==='preview'&&<div className="detail-preview"><Preview html={continuousQuestionHtml(draft)} autoHeight/>{draft.answer_html&&<details><summary>展开参考答案</summary><Preview html={draft.answer_html} height={200} title="答案预览"/></details>}{draft.transcription_status&&<p className="help-text">文字化状态：{draft.transcription_status==='pending'?'待校对，保留原始题目':draft.transcription_status==='reviewed'?'已核对':draft.transcription_status==='original_text'?'原生文字':'已提取，待核对'}{draft.transcription_warnings?.length?'；'+draft.transcription_warnings.join('；'):''}</p>}{draft.source_pages&&<details><summary>查看来源原稿</summary>{draft.source_pages.map((p,i)=><Preview key={p.id||i} html={p.html} height={350} title={`来源原稿第${i+1}页`}/>)}</details>}<div className="source-line">来源：{question.source_key||'本地题库'} · 版本 {question.revision||1}</div></div>}
 {tab==='edit'&&<div className="form-grid"><Field label="难度"><select value={draft.difficulty||3} onChange={e=>update('difficulty',Number(e.target.value))}>{[1,2,3,4,5].map(n=><option key={n} value={n}>{n} · {difficultyName(n)}</option>)}</select></Field>{(['group','chapter','lesson'] as const).map((key,i)=><Field key={key} label={['分组','章节','课时'][i]}><input value={draft[key]||''} onChange={e=>update(key,e.target.value)}/></Field>)}<Field label="知识点标签" hint="多个标签使用逗号分隔"><input value={(draft.knowledge||[]).join(', ')} onChange={e=>update('knowledge',e.target.value.split(/[,，]/).map(v=>v.trim()).filter(Boolean))}/></Field><Field label="解题方法" hint="多个方法使用逗号分隔"><input value={(draft.methods||[]).join(', ')} onChange={e=>update('methods',e.target.value.split(/[,，]/).map(v=>v.trim()).filter(Boolean))}/></Field><div className="full"><Field label="题干 HTML" hint="修改题干后点击预览检查排版；多页题目可在下方逐页编辑。"><textarea className="code-input" rows={8} value={draft.stem_html||''} onChange={e=>update('stem_html',e.target.value)}/></Field></div>{draft.pages&&draft.pages.length>1&&draft.pages.map((p,i)=><div className="full" key={p.id||i}><Field label={`第 ${i+1} 页 HTML`}><textarea className="code-input" rows={5} value={p.html} onChange={e=>update('pages',draft.pages!.map((v,j)=>j===i?{...v,html:e.target.value}:v))}/></Field></div>)}<label className="check-label full"><input type="checkbox" checked={draft.reviewed||false} onChange={e=>update('reviewed',e.target.checked)}/> 已人工核对题目内容</label></div>}
 {tab==='answer'&&<div className="stack"><label className="check-label"><input type="checkbox" checked={draft.answer_reviewed||false} onChange={e=>update('answer_reviewed',e.target.checked)}/> 答案已人工核验（教师版导出需要）</label><Field label="参考答案 HTML"><textarea rows={8} className="code-input" value={draft.answer_html||''} onChange={e=>update('answer_html',e.target.value)}/></Field><Preview html={draft.answer_html} height={170} title="答案编辑预览"/><Field label="LaTeX 源码" hint="保存公式源码，便于后续排版与校对。"><textarea rows={5} className="code-input" value={draft.latex||''} onChange={e=>update('latex',e.target.value)}/></Field></div>}
 {tab==='notes'&&<div className="stack"><Field label="教学笔记" hint="记录讲解思路、易错提醒或课堂反馈。"><textarea rows={9} value={draft.notes||''} onChange={e=>update('notes',e.target.value)} placeholder="例如：先引导学生寻找等量关系，再讨论两种解法…"/></Field><h4>相关题目推荐</h4>{recommendations.length?recommendations.slice(0,5).map(r=><button className="recommendation" key={r.id} onClick={()=>onOpen(r.id)}><BookOpen size={17}/><div><b>查看题目 {r.id}</b><Tags values={r.knowledge}/><small className="recommendation-reason">{r.recommendation_group} · {r.recommendation_reason}</small></div><span>{difficultyName(r.difficulty)} <ArrowRight size={13}/></span></button>):<p className="muted">当前暂无相关题目，请先在“内容与分类”中标注知识点，再查找同类题。</p>}</div>}
 <div className="modal-actions"><span className="muted">修改会保存在本机题库</span><Button onClick={closeEditor}>关闭</Button><Button className="primary" disabled={saving} onClick={save}>{saving?<LoaderCircle size={16} className="spin"/>:<Save size={16}/>} 保存修改</Button></div></Modal>;
}

const BasketQuestionPreview=memo(function BasketQuestionPreview({question,flushTop=false,flushBottom=false}:{question:Question;flushTop?:boolean;flushBottom?:boolean}){
 return <div className="basket-question-preview"><Preview html={continuousQuestionHtml(question)} autoHeight flushTop={flushTop} flushBottom={flushBottom} title={`题${question.id}完整题干`}/></div>;
});

function paperState(paperName:string,paperIds:number[],paperItems:Record<number,BasketItem>,paperSettings:PaperSettings){return JSON.stringify({name:paperName,settings:{default_score:paperSettings.default_score,answer_space:paperSettings.answer_space,space_mode:paperSettings.space_mode||'auto',answer_placeholder:paperSettings.answer_placeholder??false},items:paperIds.map(id=>({question_id:id,score:paperItems[id]?.score??paperSettings.default_score,answer_space:paperItems[id]?.answer_space??paperSettings.answer_space}))});}
function paperFromBasket(basket:Basket|null,selected:number[]){
 const settings:PaperSettings={...basket?.settings,default_score:basket?.settings?.default_score??5,answer_space:basket?.settings?.answer_space??3,space_mode:basket?.settings?.space_mode||'auto',answer_placeholder:basket?.settings?.answer_placeholder??false};
 return {name:basket?.name??'数学课堂练习',ids:basket?(basket.question_ids??basket.items?.map(item=>item.question_id)??[]):selected,items:Object.fromEntries((basket?.items||[]).map(item=>[item.question_id,item])),settings};
}
function Baskets({visible=true,selected,setSelected,open,toast,onCount}:{visible?:boolean;selected:number[];setSelected:(s:number[])=>void;open:(id:number)=>void;toast:(m:string,e?:boolean)=>void;onCount:(count:number)=>void}){
 // Restored selections are the starting draft, not edits against an empty basket.
 const [initial]=useState(()=>paperFromBasket(null,selected));const [baseline,setBaseline]=useState(()=>paperState(initial.name,initial.ids,initial.items,initial.settings));
 const [baskets,setBaskets]=useState<Basket[]>([]);const [current,setCurrent]=useState<Basket|null>(null);const [name,setName]=useState(initial.name);const [ids,setIds]=useState<number[]>(initial.ids);const [questions,setQuestions]=useState<Record<number,Question>>({});const [questionErrors,setQuestionErrors]=useState<Record<number,string>>({});const [questionVersion,setQuestionVersion]=useState(0);const [settings,setSettings]=useState<PaperSettings>(initial.settings);const [items,setItems]=useState<Record<number,BasketItem>>(initial.items);const [busy,setBusy]=useState(false);const [teacher,setTeacher]=useState(false);const [format,setFormat]=useState('docx');
 const livePaper=paperState(name,ids,items,settings);const livePaperRef=useRef(livePaper);livePaperRef.current=livePaper;
 const adopt=(basket:Basket|null,updateFields=true)=>{const draft=paperFromBasket(basket,selected);setCurrent(basket);setBaseline(paperState(draft.name,draft.ids,draft.items,draft.settings));if(updateFields){setName(draft.name);setIds(draft.ids);setItems(draft.items);setSettings(draft.settings);}};
 const previousSelection=useRef(selected);
 useEffect(()=>{const added=selected.filter(id=>!previousSelection.current.includes(id));previousSelection.current=selected;if(added.length){setIds(current=>Array.from(new Set([...current,...added])));}},[selected]);
 useEffect(()=>{onCount(ids.length);},[ids,onCount]);
 const load=useCallback(()=>api<unknown>('/baskets').then(v=>setBaskets(list<Basket>(v))).catch(e=>toast(e.message,true)),[toast]);useEffect(()=>{load();},[load]);
 const cacheRun=useRef(0);const cache=useRef<Record<number,Question>>({});
 useEffect(()=>onQuestionsChanged(change=>{
  if(change.ids){for(const id of change.ids)delete cache.current[id];setQuestions(current=>Object.fromEntries(Object.entries(current).filter(([id])=>!change.ids!.includes(Number(id)))));}
  else{cache.current={};setQuestions({});}
  cacheRun.current++;setQuestionErrors({});setQuestionVersion(value=>value+1);
 }),[]);
 useEffect(()=>{
  const run=++cacheRun.current;
  const missing=ids.filter(id=>!cache.current[id]);
  if(!missing.length)return;
  let cancelled=false;
  getQuestionsBatch<Question>(missing).then(loaded=>{
   if(cancelled||run!==cacheRun.current)return;
   const byId=new Map(loaded.map(item=>[item.id,item]));
   const nextCache={...cache.current};
   for(const id of missing){const item=byId.get(id);if(item)nextCache[id]=item;}
   cache.current=nextCache;
   setQuestions(current=>({...current,...Object.fromEntries(byId)}));
   setQuestionErrors(current=>{
    const next={...current};
    for(const id of missing){if(byId.has(id))delete next[id];else next[id]='题目不存在';}
    return next;
   });
  }).catch(e=>{
   if(cancelled||run!==cacheRun.current)return;
   const message=(e as Error).message;
   setQuestionErrors(current=>({...current,...Object.fromEntries(missing.map(id=>[id,message]))}));
  });
  return()=>{cancelled=true;};
 },[ids,questionVersion]);
 const pickRun=useRef(0);
 const pick=(value:string)=>{const request=++pickRun.current;void coordinateUnsaved(()=>{if(!value){adopt(null);return;}const loadBasket=Promise.all([api<Basket>('/baskets/'+value),isDesktop()?api<Question[]>('/baskets/'+value+'/questions').catch(()=>[] as Question[]):Promise.resolve([] as Question[])]);void loadBasket.then(([basket,preloaded])=>{if(request!==pickRun.current)return;void coordinateUnsaved(()=>{if(request!==pickRun.current)return;if(preloaded.length){const nextCache={...cache.current};const added:Record<number,Question>={};for(const item of preloaded){nextCache[item.id]=item;added[item.id]=item;}cache.current=nextCache;setQuestions(current=>({...current,...added}));}adopt(basket);},key=>key==='basket');}).catch(e=>toast((e as Error).message,true));},key=>key==='basket');};
 const saveOperation=useSaveOperation(async()=>{
  const submitted=livePaperRef.current;const paper=JSON.parse(submitted) as {name:string;items:BasketItem[];settings:PaperSettings};
  if(!paper.items.length){toast('请先从题库选择题目',true);return null;}if(!paper.name.trim()){toast('请输入试卷名称',true);return null;}
  setBusy(true);try{
   const body={...paper,question_ids:paper.items.map(item=>item.question_id)};
   const result=await api<Basket>(current?'/baskets/'+current.id:'/baskets',json(current?'PATCH':'POST',body));
   if(!saveOperation.alive.current)return null;
   const full=result;adopt(full,livePaperRef.current===submitted);void load();toast('题篮已保存');return full;
  }catch(e){if(saveOperation.alive.current)toast((e as Error).message,true);return null;}finally{if(saveOperation.alive.current)setBusy(false);}
 });
 const save=saveOperation.save;
 const basketDirty=livePaper!==baseline;useUnsavedChanges('basket',basketDirty,save,()=>{const saved=JSON.parse(baseline);setName(saved.name);setSettings(saved.settings);setItems(Object.fromEntries(saved.items.map((item:BasketItem)=>[item.question_id,item])));setIds(saved.items.map((item:BasketItem)=>item.question_id));},()=>saveOperation.pending.current);
 const removeBasket=async()=>{if(!current||busy)return;const id=current.id;setBusy(true);try{await api('/baskets/'+id,{method:'DELETE'});setBaskets(value=>value.filter(b=>b.id!==id));adopt(null);toast('题篮已删除');}catch(e){toast((e as Error).message,true);}finally{setBusy(false);}};

 const download=async()=>{
   if(!isDesktop()){toast('旧网页导出已停用，请从“启动斐常有数.cmd”打开当前桌面版导出',true);return;}
   const basket=await save();
   if(!basket)return;
   setBusy(true);
   try{
     const saved=await exportFile({source:{kind:'basket',basket_id:basket.id},format:format as ExportFormat,teacher});
     if(saved){
       const files=savedExportFiles(saved);
       const images=files.reduce((n,f)=>n+(f.image_body_question_ids?.length??0),0);
       toast(images?`文件已保存，${images} 道题仍为原图，印发前请核对`:'文件已保存：'+files[0].filename);
     }
   }catch(e){toast((e as Error).message,true);}finally{setBusy(false);}
 };
 const changeAnswerLines=(value:number)=>{const lines=Math.min(30,Math.max(0,Math.trunc(value)));setSettings(v=>({...v,answer_space:lines}));setItems(v=>Object.fromEntries(ids.map(id=>[id,{question_id:id,score:v[id]?.score??settings.default_score,answer_space:lines}])));};
 const move=(index:number,offset:number)=>{const next=[...ids];[next[index],next[index+offset]]=[next[index+offset],next[index]];setIds(next);};const total=ids.reduce((sum,id)=>sum+(items[id]?.score??settings.default_score),0);
 return <><div className="page-heading workspace-heading basket-page-heading"><h1>组卷题篮</h1></div><div className="builder-layout"><section className="panel basket-toolbar"><div className="basket-first-row"><Field label="试卷名称"><input value={name} onChange={e=>setName(e.target.value)} placeholder="为这份试卷命名"/></Field><span className="inline-stats">{ids.length} 道 · 总分 <b>{total}</b> 分</span><Button className="basket-delete" onClick={removeBasket} disabled={busy||!current}><Trash2 size={17}/> 删除题篮</Button><Button className="primary" onClick={save} disabled={busy}><Save size={17}/> 保存题篮</Button><Button disabled={busy||!ids.length} onClick={download}>{busy?<LoaderCircle size={17} className="spin"/>:<Download size={17}/>} 生成并下载</Button></div><div className="basket-common"><Field label="已存题篮"><select value={current?.id||''} disabled={busy} onChange={e=>pick(e.target.value)}><option value="">新建题篮 / 本次入选</option>{baskets.map(b=><option key={b.id} value={b.id}>{b.name}</option>)}</select></Field><Field label="文件格式"><select value={format} onChange={e=>setFormat(e.target.value)}><option value="docx">Word 文档 · DOCX</option><option value="pdf">打印文档 · PDF</option><option value="html">网页文档 · HTML</option></select></Field><label className="answer-lines-field"><span>大题基础空行</span><input aria-label="大题基础空行" type="number" min={0} max={30} step={1} value={settings.answer_space} onChange={e=>changeAnswerLines(Number(e.target.value))}/><span>行</span></label><div className="basket-version"><div className="segmented"><button className={!teacher?'active':''} onClick={()=>setTeacher(false)}>学生版</button><button className={teacher?'active':''} onClick={()=>setTeacher(true)}>教师版</button></div></div><button className="text-link" onClick={()=>{const el=document.querySelector<HTMLDetailsElement>('.basket-settings');if(el)el.open=!el.open;}}><Settings size={15}/> 组卷设置</button></div><p className="help-text">{ids.some(id=>questions[id]?.transcription_status==='pending')?'本篮含文字化待处理题目，部分内容仍使用原稿图片，请先校对。':ids.some(id=>questions[id]?.transcription_status==='structured_candidate')?'本篮含自动提取题目，请在印发前核对公式和条件。':''}</p><details className="basket-settings"><summary><Settings size={15}/> 组卷设置 · 分值、留白与占位</summary><div className="basket-settings-grid"><div className="basket-settings-group"><div className="two-fields"><Field label="默认分值"><input type="number" min={0} value={settings.default_score} onChange={e=>setSettings(v=>({...v,default_score:Math.max(0,Number(e.target.value))}))}/></Field></div><label className="placeholder-setting"><input type="checkbox" checked={settings.answer_placeholder??false} disabled={format==='html'} onChange={e=>setSettings(v=>({...v,answer_placeholder:e.target.checked}))}/><span>添加答题占位符 ▲</span></label><p className="help-text">在答题括号和填空线中央添加▲，仅用于Word／PDF</p></div><div className="basket-settings-group"><Field label="答题空间"><select value={settings.space_mode??'auto'} onChange={e=>setSettings(v=>({...v,space_mode:e.target.value as 'auto'|'manual'}))}><option value="auto">按题型安排</option><option value="manual">逐题自定义留白</option></select></Field><p className="help-text">自动模式以“大题基础空行”为目标，按图文位置和同排图数折算，只补足剩余行数；选择、填空不追加空行。手动模式使用题目保存的行数。</p><p className="help-text">{teacher?'含已人工核验的参考答案，便于备课与批改。':'预留答题空间，适合课堂练习与测验。'}</p></div><button className="text-link clear-selection" onClick={()=>{setSelected([]);toast('已清空本次入选记录');}}>清空题库中的入选记录</button></div></details></section><section className="panel">{ids.length===0?<Empty title="题篮还是空的" detail="在我的题库中勾选题目，然后回到这里编排试卷。" icon={<ClipboardList size={32}/>}/>:<div className="basket-items">{ids.map((id,i)=><div className="basket-item" key={id}><span className="order-number">{String(i+1).padStart(2,'0')}</span><div className="basket-item-content"><div className="basket-item-heading"><button className="item-title" onClick={()=>open(id)}>{`查看题目 ${id}`}</button><label className="basket-item-score">分值 <input aria-label={`第${i+1}题分值`} type="number" min={0} step={0.5} value={items[id]?.score??settings.default_score} onChange={e=>setItems(v=>({...v,[id]:{question_id:id,answer_space:v[id]?.answer_space??settings.answer_space,score:Math.max(0,Number(e.target.value))}}))}/></label><div className="reorder"><button disabled={i===0} aria-label="上移" onClick={()=>move(i,-1)}><ArrowUp size={16}/></button><button disabled={i===ids.length-1} aria-label="下移" onClick={()=>move(i,1)}><ArrowDown size={16}/></button><button className="danger-text" aria-label="移除题目" onClick={()=>setIds(ids.filter(v=>v!==id))}><Trash2 size={16}/></button></div></div>{!!questions[id]?.knowledge?.length&&<Tags values={questions[id]?.knowledge}/>}{questions[id]?.transcription_status==='pending'&&<span className="tag amber-tag">文字化待处理 · 保留原稿</span>}{questions[id]?.transcription_status==='structured_candidate'&&<span className="tag amber-tag">已提取文字 · 待校对</span>}{questions[id]?(visible?<BasketQuestionPreview question={questions[id]} flushTop flushBottom/>:<div className="basket-question-preview" style={{minHeight:80}}/>):questionErrors[id]?<div className="error-panel" role="alert"><span>{questionErrors[id]}</span><Button onClick={()=>{setQuestionErrors(current=>{const next={...current};delete next[id];return next;});setQuestionVersion(value=>value+1);}}>重试题目 {id}</Button></div>:<p className="muted">正在加载题干与题图…</p>}</div></div>)}</div>}<div className="basket-summary">已编排 <b>{ids.length}</b> 道题目 <span>总分 <strong>{total}</strong> 分</span></div></section></div></>;
}

function MistakeNote({mistake,onSaved,disabled=false}:{mistake:Mistake;onSaved:(notes:string)=>void;disabled?:boolean}){
 const [editing,setEditing]=useState(false);const [draft,setDraft]=useState(mistake.notes||'');const [baseline,setBaseline]=useState(mistake.notes||'');const [error,setError]=useState('');const live=useRef(draft);live.current=draft;
 useEffect(()=>{if(draft===baseline){setDraft(mistake.notes||'');setBaseline(mistake.notes||'');}},[mistake.notes]);
 const operation=useSaveOperation(async()=>{
  const submitted=live.current;if(submitted===baseline){setEditing(false);return true;}
  setError('');try{await api('/mistakes/'+mistake.id,json('PATCH',{notes:submitted}));if(!operation.alive.current)return false;setBaseline(submitted);onSaved(submitted);if(live.current===submitted)setEditing(false);return true;}catch(e){if(operation.alive.current)setError((e as Error).message);return false;}
 });
 const {save,saving}=operation;
 useUnsavedChanges('mistake:'+mistake.id,draft!==baseline,save,()=>{setDraft(baseline);setEditing(false);setError('');},()=>operation.pending.current);
 return <div className="mistake-note">{editing?<textarea aria-label="错题笔记" title="离开输入框自动保存，Ctrl+Enter 保存" autoFocus rows={3} value={draft} readOnly={disabled} onChange={e=>{setDraft(e.target.value);setError('');}} onBlur={()=>void save()} onKeyDown={e=>{if(e.key==='Enter'&&(e.ctrlKey||e.metaKey)){e.preventDefault();void save();}}}/>:<p className={cx('mistake-note-text',!draft&&'muted')} title={disabled?"正在更新，请稍候":"双击编辑笔记"} onDoubleClick={()=>{if(!disabled)setEditing(true);}}>{draft||'双击添加笔记'}</p>}{(saving||error)&&<div className="mistake-note-status" role="status">{saving?'保存中…':<><span className="note-error">保存失败：{error}</span><Button disabled={disabled} onClick={()=>void save()}>重试保存</Button></>}</div>}</div>;
}
function Mistakes({visible=true,open,toast,refresh,selected,onAdd,onAddMany,onBuild,onCount}:{visible?:boolean;open:(id:number)=>void;toast:(m:string,e?:boolean)=>void;refresh:number;selected:number[];onAdd:(id:number)=>void;onAddMany:(ids:number[])=>void;onBuild:(ids:number[])=>void;onCount:(count:number)=>void}){
 const [items,setItems]=useState<Mistake[]>([]);const [picked,setPicked]=useState<number[]>([]);const [deleting,setDeleting]=useState<number[]>([]);const [loading,setLoading]=useState(true);const [error,setError]=useState('');
 useEffect(()=>{if(!loading&&!error)onCount(items.length);},[items,loading,error,onCount]);
 const loadRun=useRef(0);const mounted=useRef(true);
 const load=useCallback(()=>{void coordinateUnsaved(async()=>{if(!mounted.current)return;const request=++loadRun.current;setLoading(true);try{const next=list<Mistake>(await api<unknown>('/mistakes'));if(request!==loadRun.current)return;setItems(next);setPicked(current=>current.filter(id=>next.some(m=>m.question_id===id)));setError('');}catch(e){if(request===loadRun.current)setError((e as Error).message);}finally{if(request===loadRun.current)setLoading(false);}},key=>key.startsWith('mistake:'));},[]);useEffect(()=>{load();},[load,refresh]);useEffect(()=>{mounted.current=true;return()=>{mounted.current=false;loadRun.current++;};},[]);
 const toggle=(id:number)=>setPicked(current=>current.includes(id)?current.filter(value=>value!==id):[...current,id]);
 const pickedItems=items.filter(m=>picked.includes(m.question_id));
 const remove=(m:Mistake)=>{void coordinateUnsaved(async()=>{setDeleting(current=>[...current,m.id]);try{await api('/mistakes/'+m.id,{method:'DELETE'});setItems(current=>current.filter(item=>item.id!==m.id));setPicked(current=>current.filter(id=>id!==m.question_id));toast('已从错题本删除');}catch(e){toast((e as Error).message,true);}finally{setDeleting(current=>current.filter(id=>id!==m.id));}},key=>key==='mistake:'+m.id);};
 return <><div className="page-heading workspace-heading mistakes-heading"><h1>错题本</h1><div className="inline-stats">共 <b>{items.length}</b> 道题</div><div className="detail-buttons"><Button disabled={loading||!!error||!pickedItems.some(m=>!selected.includes(m.question_id))} onClick={()=>onAddMany(pickedItems.map(m=>m.question_id))}><Plus size={16}/> 选中加入题篮{pickedItems.length>0&&`（${pickedItems.length}）`}</Button><Button className="primary" disabled={loading||!!error||!items.length} onClick={()=>onBuild(items.map(m=>m.question_id))}><ClipboardList size={16}/> 错题组卷</Button><Button onClick={load}><RefreshCw size={16}/> 刷新</Button></div></div>{error&&<div className="error-panel">{error}</div>}{loading&&<div className="loading"><LoaderCircle className="spin"/> 正在读取错题…</div>}{!loading&&items.length===0?<Empty title="暂无错题" detail="在题目详情中点击“加入错题本”，可添加笔记。" icon={<ListChecks size={32}/>}/>:<div className="mistake-list">{items.map(m=><article className="panel mistake-card" key={m.id}><div className="mistake-card-heading"><label className="checkbox mistake-check"><input aria-label={`选中错题${m.question_id}`} type="checkbox" checked={picked.includes(m.question_id)} disabled={deleting.includes(m.id)} onChange={()=>toggle(m.question_id)}/><span/></label><span className="question-id">NO. {String(m.question_id).padStart(4,'0')}</span><button className="item-title" onClick={()=>open(m.question_id)}>{`查看题目 ${m.question_id}`}</button><div className="mistake-card-actions"><Button disabled={selected.includes(m.question_id)||deleting.includes(m.id)} onClick={()=>onAdd(m.question_id)}><Plus size={15}/> {selected.includes(m.question_id)?'已入题篮':'加入题篮'}</Button><button className="btn mistake-delete" aria-label={`删除错题${m.question_id}`} disabled={deleting.includes(m.id)} onClick={()=>remove(m)}>{deleting.includes(m.id)?<LoaderCircle className="spin" size={15}/>:<Trash2 size={15}/>} 删除</button></div></div><MistakeNote mistake={m} disabled={loading||deleting.includes(m.id)} onSaved={notes=>setItems(current=>current.map(item=>item.id===m.id?{...item,notes}:item))}/>{visible&&m.question&&<div className="mistake-preview"><Preview html={continuousQuestionHtml(m.question)} title={`错题${m.question_id}完整题干`} autoHeight flushTop flushBottom/></div>}</article>)}</div>}</>;
}

type CatalogNode={id:string;title?:string;number?:string|number;kind:'course'|'chapter'|'lesson'|'source'|'topic'|'section'|'question';question_ids:number[];children:CatalogNode[];question_id?:number};
type PackagePreview={preview_id:string;structure?:ImportStructure;package:{id:string;title:string;revision:string|number};counts:{new:number;updated:number;unchanged:number;conflicts:number};changes:{key:string;id?:number;number?:string;path?:string[];kind:'new'|'updated'|'unchanged'|'conflict';fields:string[];local?:Question;incoming?:Question}[]};
function CatalogCheck({total,pickedCount,onChange,label}:{total:number;pickedCount:number;onChange:()=>void;label:string}){
 const input=useRef<HTMLInputElement>(null);
 useEffect(()=>{if(input.current)input.current.indeterminate=pickedCount>0&&pickedCount<total;},[pickedCount,total]);
 return <input ref={input} type="checkbox" aria-label={label} checked={total>0&&pickedCount===total} disabled={!total} onChange={onChange}/>;
}
type CatalogTreeProps={sources:CatalogNode[];picked:ReadonlySet<number>;pickedCounts:ReadonlyMap<string,number>;toggle:(ids:number[])=>void;activate:(node:CatalogNode)=>void;activeId?:string;selected:ReadonlySet<number>};
function CatalogBranch({node,expanded,onExpand,...props}:Omit<CatalogTreeProps,'sources'|'picked'>&{node:CatalogNode;expanded:Record<string,boolean>;onExpand:(id:string,open:boolean)=>void}){
 const {pickedCounts,toggle,activate,activeId,selected}=props;
 const children=node.children.length===1&&node.children[0].kind==='source'?node.children[0].children:node.children;
 const isOpen=expanded[node.id]??node.kind==='course';
 const pickedCount=pickedCounts.get(node.id)??0;
 const row=<><CatalogCheck total={node.question_ids.length} pickedCount={pickedCount} onChange={()=>toggle(node.question_ids)} label={`选择${node.kind==='question'?node.question_id:node.title}`}/><button className={cx('catalog-node-title',activeId===node.id&&'active')} onClick={()=>activate(node)}>{node.kind==='question'?`题 ${node.number??node.question_id}`:node.title}</button><small>{node.question_ids.length} 题</small>{node.question_id&&selected.has(node.question_id)&&<small className="catalog-in-basket">已在题篮</small>}</>;
 return children.length?<details className="catalog-branch" data-node-id={node.id} open={isOpen} onToggle={event=>{if(event.target===event.currentTarget&&event.currentTarget.open!==isOpen)onExpand(node.id,event.currentTarget.open);}}><summary><span className="catalog-node-row">{row}</span></summary>{isOpen&&<div className="catalog-children">{children.map(child=><CatalogBranch key={child.id} node={child} expanded={expanded} onExpand={onExpand} {...props}/>)}</div>}</details>:<div className="catalog-node-row catalog-leaf" data-node-id={node.id}>{row}</div>;
}
const CatalogTree=memo(function CatalogTree({sources,picked,...props}:Omit<CatalogTreeProps,'pickedCounts'>){
 const [expanded,setExpanded]=useState<Record<string,boolean>>({});
 const onExpand=useCallback((id:string,open:boolean)=>setExpanded(current=>({...current,[id]:open})),[]);
 const pickedCounts=useMemo(()=>{
  const counts=new Map<string,number>();
  if(!picked.size)return counts;
  const visit=(node:CatalogNode):number=>{
   const childSum=node.children.reduce((sum,child)=>sum+visit(child),0);
   let count=childSum;
   if(!node.children.length||node.children.reduce((sum,child)=>sum+child.question_ids.length,0)!==node.question_ids.length){
    count=0;
    for(const id of node.question_ids)if(picked.has(id))count++;
   }
   counts.set(node.id,count);
   return count;
  };
  sources.forEach(visit);
  return counts;
 },[sources,picked]);
 return <aside className="panel catalog-tree" aria-label="原资料目录树">{sources.map(source=><CatalogBranch key={source.id} node={source} expanded={expanded} onExpand={onExpand} pickedCounts={pickedCounts} {...props}/>)}</aside>;
});
type Catalog={sources:CatalogNode[];uncatalogued_count:number};
const emptyCatalog:Catalog={sources:[],uncatalogued_count:0};
function SourceCatalog({refresh,cache,visible=true,selected,append,open,toast}:{refresh:number;cache:CatalogCacheHandle;visible?:boolean;selected:number[];append:(ids:number[])=>void;open:(id:number)=>void;toast:(m:string,e?:boolean)=>void}){
 const [snapshot,setSnapshot]=useState<{refresh:number;data:Catalog}|null>(null);
 const catalog=snapshot?.data??emptyCatalog;const ready=snapshot?.refresh===refresh;
 const [picked,setPicked]=useState<number[]>([]);const [loading,setLoading]=useState(true);const [error,setError]=useState('');const [catalogRetry,setCatalogRetry]=useState(0);const [exporting,setExporting]=useState('');const [answerLines,setAnswerLines]=useState(3);const [answerPlaceholder,setAnswerPlaceholder]=useState(false);
 const [activeId,setActiveId]=useState('');const [page,setPage]=useState(1);const [retry,setRetry]=useState(0);
 const [preview,setPreview]=useState<{questions:Record<number,Question>;loading:boolean;error:string}>({questions:{},loading:false,error:''});
 const nodes=useMemo(()=>{const result=new Map<string,CatalogNode>();const visit=(node:CatalogNode)=>{result.set(node.id,node);node.children.forEach(visit);};catalog.sources.forEach(visit);return result;},[catalog]);
 const active=nodes.get(activeId)||catalog.sources[0];const visibleIds=active?.question_ids;
 const pages=Math.max(1,Math.ceil((visibleIds?.length||0)/QUESTION_PAGE_SIZE));const currentPage=Math.min(page,pages);
 const pageIds=useMemo(()=>visibleIds?.slice((currentPage-1)*QUESTION_PAGE_SIZE,currentPage*QUESTION_PAGE_SIZE)||[],[visibleIds,currentPage]);
 useEffect(()=>{if(!visible||ready)return;let cancelled=false;if(!snapshot)setLoading(true);setError('');cache.catalog().then(data=>{if(!cancelled){setSnapshot({refresh,data});setLoading(false);}}).catch(e=>{if(!cancelled){setError(e.message);setLoading(false);}});return()=>{cancelled=true;};},[cache,visible,ready,refresh,catalogRetry]);
 useEffect(()=>{if(ready)setPage(value=>Math.min(value,pages));},[pages,ready]);
 useEffect(()=>{
  if(!visible||!ready)return;let cancelled=false;
  const initial:Record<number,Question>={};
  const missing:number[]=[];
  for(const id of pageIds){const item=cache.peek(id);if(item)initial[id]=item;else missing.push(id);}
  if(!missing.length){setPreview({questions:initial,loading:false,error:''});return;}
  setPreview({questions:initial,loading:true,error:''});
  cache.questions(missing)
   .then(loaded=>{if(!cancelled)setPreview({questions:{...initial,...loaded},loading:false,error:''});})
   .catch(e=>{if(!cancelled)setPreview({questions:initial,loading:false,error:(e as Error).message});});
  return()=>{cancelled=true;};
 },[cache,visible,ready,pageIds,retry,refresh]);
 const questions=preview.questions;const previewLoading=preview.loading;const previewError=preview.error;
 const pickedSet=useMemo(()=>new Set(picked),[picked]);const selectedSet=useMemo(()=>new Set(selected),[selected]);
 const ordered=useMemo(()=>Array.from(new Set(catalog.sources.flatMap(source=>source.question_ids))).filter(id=>pickedSet.has(id)),[catalog,pickedSet]);
 const toggle=useCallback((ids:number[])=>setPicked(current=>{const chosen=new Set(current);return ids.every(id=>chosen.has(id))?current.filter(id=>!ids.includes(id)):Array.from(new Set([...current,...ids]));}),[]);
 const activate=useCallback((node:CatalogNode)=>{setActiveId(node.id);setPage(1);},[]);
 const download=async(format:ExportFormat)=>{
   setExporting(format);
   try{
     const saved=await exportFile({source:{kind:'catalog',question_ids:ordered},format,teacher:false,
       settings:{space_mode:'auto',answer_space:answerLines,answer_placeholder:answerPlaceholder}});
     if(saved){
       const files=savedExportFiles(saved);
       toast(files.length>1?`已分别保存 ${files.length} 个文件`:'文件已保存：'+files[0].filename);
     }
   }catch(e){toast((e as Error).message,true);}finally{setExporting('');}
 };
 return <section className="source-catalog"><div className="panel catalog-toolbar"><div><h2>原资料目录</h2></div><label className="answer-lines-field"><span>大题基础空行</span><input aria-label="目录大题基础空行" type="number" min={0} max={30} step={1} value={answerLines} onChange={e=>setAnswerLines(Math.min(30,Math.max(0,Math.trunc(Number(e.target.value)))))}/><span>行</span></label><label className="placeholder-setting"><input type="checkbox" aria-label="目录添加答题占位符" checked={answerPlaceholder} disabled={!!exporting} onChange={e=>setAnswerPlaceholder(e.target.checked)}/><span>添加答题占位符 ▲</span></label><Button disabled={!ordered.length} onClick={()=>append(ordered)}><Plus size={15}/> 追加题篮</Button><Button disabled={!ordered.length||!!exporting} onClick={()=>download('html')}><Download size={15}/> {exporting==='html'?'正在生成…':'下载 HTML'}</Button><Button disabled={!ordered.length||!!exporting} onClick={()=>download('pdf')}><Download size={15}/> {exporting==='pdf'?'正在生成…':'选题 PDF'}</Button><Button disabled={!ordered.length||!!exporting} onClick={()=>download('docx')}><Download size={15}/> {exporting==='docx'?'正在生成…':'选题 Word'}</Button></div>
 {(!snapshot&&(loading||!error))?<div className="loading"><LoaderCircle className="spin"/> 正在读取目录…</div>:error?<div className="error-panel" role="alert">{error}<Button onClick={()=>setCatalogRetry(value=>value+1)}>重新加载</Button></div>:catalog.sources.length?<div className="catalog-layout">
 <CatalogTree sources={catalog.sources} picked={pickedSet} toggle={toggle} activate={activate} activeId={active?.id} selected={selectedSet}/>
 <div className="catalog-question-list" aria-busy={previewLoading}>
 {previewError&&<div className="error-panel" role="alert">{previewError}<Button onClick={()=>setRetry(value=>value+1)}>重新加载</Button></div>}
 {visible&&<div className="question-grid">{pageIds.map(id=>{const question=questions[id];return <article className="question-card" key={id}>{question?<><QuestionCardHeader question={question} selection={<CatalogCheck total={1} pickedCount={pickedSet.has(id)?1:0} onChange={()=>toggle([id])} label={`目录勾选${id}`}/>} source={[question.chapter,question.lesson].filter(Boolean).join(' / ')||active?.title||'待分类'} onOpen={()=>open(id)}/><BasketQuestionPreview question={question} flushTop flushBottom/>{question.knowledge?.length>0&&<div className="card-tags"><Tags values={question.knowledge}/></div>}</>:<div className="loading">{previewLoading?<><LoaderCircle className="spin"/> 正在加载题目…</>:'题目未加载'}</div>}</article>;})}</div>}
 {active&&visibleIds&&visibleIds.length>QUESTION_PAGE_SIZE&&<div className="pagination catalog-pagination"><span>目录第 {(currentPage-1)*QUESTION_PAGE_SIZE+1}–{Math.min(currentPage*QUESTION_PAGE_SIZE,visibleIds.length)} 题 · 共 {visibleIds.length} 题</span><div><button aria-label="目录上一页" disabled={currentPage<=1} onClick={()=>setPage(currentPage-1)}><ChevronLeft size={17}/></button><span>{currentPage} / {pages}</span><button aria-label="目录下一页" disabled={currentPage>=pages} onClick={()=>setPage(currentPage+1)}><ChevronRight size={17}/></button></div></div>}</div></div>:<Empty title="暂无原资料目录" detail="导入包含原资料目录的数据包后，可在这里按目录选题。" icon={<FolderOpen size={28}/>}/>}
 <p className="help-text">{catalog.uncatalogued_count>0?`另有 ${catalog.uncatalogued_count} 道题未编入目录，可在“题目列表”中查找。`:'所选题目按原资料顺序下载或追加。HTML 合并为一个文件；Word、PDF 按原课时分别保存。已有题篮选择会保留。'}</p></section>;
}
function PackageComparison({change,previewId}:{previewId?:string;change:PackagePreview['changes'][number]}){const [expanded,setExpanded]=useState(false);return <details onToggle={e=>setExpanded(e.currentTarget.open)}><summary>{change.kind==='conflict'?'对照本地与新版题目':'预览题目'}</summary>{expanded&&<div className={cx('package-question-preview',!!change.local&&'has-local')}>{change.local&&<div><h4>本地版本</h4><Preview html={continuousQuestionHtml(change.local)} autoHeight title={`${change.id??change.key}本地版本`}/></div>}{change.incoming&&<div><h4>新版题目</h4><Preview assetPreviewId={previewId} html={continuousQuestionHtml(change.incoming)} autoHeight title={`${change.id??change.key}新版题目`}/></div>}</div>}</details>;}
function Imports({toast,onDone}:{toast:(m:string,e?:boolean)=>void;onDone:()=>void}){
 const [file,setFile]=useState<File|null>(null);const [preview,setPreview]=useState<PackagePreview|null>(null);const [incoming,setIncoming]=useState<string[]>([]);const [busy,setBusy]=useState(false);const [error,setError]=useState('');const [result,setResult]=useState<{new:number;updated:number;kept_local:number}|null>(null);
 const [exporting,setExporting]=useState(false);
 const exportLibrary=async()=>{setExporting(true);try{const saved=await libraryExport();if(saved)toast(`已导出全部 ${saved.count??0} 题：${saved.filename}`);}catch(e){toast((e as Error).message,true);}finally{setExporting(false);}};
 const desktop=isDesktop();const activeToken=useRef<string|null>(null);const requestRun=useRef(0);
 const [importProgress,setImportProgress]=useState<DesktopTask|null>(null);const previewTask=useRef<string|null>(null);const previewPending=useRef(false);
 useEffect(()=>{if(!desktop)return;let disposed=false;let cleanup:(()=>void)|undefined;void onTaskProgress(task=>{if(!disposed&&previewPending.current&&task.kind==='package_preview'){if(!previewTask.current&&task.status==='queued')previewTask.current=task.task_id;if(previewTask.current===task.task_id)setImportProgress(task);}}).then(unlisten=>{if(disposed)unlisten();else cleanup=unlisten;});return()=>{disposed=true;cleanup?.();};},[desktop]);

 const cancelPreview=useCallback((token:string|null)=>{if(desktop&&token)void api('/packages/cancel',json('POST',{preview_id:token})).catch(()=>{});},[desktop]);
 const clearPreview=()=>{cancelPreview(activeToken.current);activeToken.current=null;setPreview(null);setIncoming([]);};
 useEffect(()=>()=>{requestRun.current+=1;cancelPreview(activeToken.current);activeToken.current=null;},[cancelPreview]);
 const upload=async()=>{if(!desktop&&!file)return;const request=++requestRun.current;setBusy(true);previewPending.current=true;previewTask.current=null;setImportProgress(null);setError('');clearPreview();setResult(null);try{let init:RequestInit={method:'POST'};if(!desktop){const form=new FormData();form.append('file',file!);init={...init,body:form};}const next=await api<PackagePreview|null>('/packages/preview',init);if(request!==requestRun.current){cancelPreview(next?.preview_id||null);return;}activeToken.current=next?.preview_id||null;setPreview(next);}catch(e){if(request===requestRun.current)setError((e as Error).message);}finally{if(request===requestRun.current){previewPending.current=false;setBusy(false);}}};
 const apply=async()=>{if(!preview)return;const request=++requestRun.current;setBusy(true);setError('');try{const saved=await api<{new:number;updated:number;kept_local:number}>('/packages/apply',json('POST',{preview_id:preview.preview_id,use_incoming:incoming}));if(request!==requestRun.current)return;setResult(saved);activeToken.current=null;setPreview(null);onDone();toast('数据包已导入');}catch(e){if(request===requestRun.current)setError((e as Error).message);}finally{if(request===requestRun.current)setBusy(false);}};
 return <><div className="page-heading workspace-heading"><h1>资料导入</h1></div>
 <section className="panel package-upload"><h2>导入 ZIP 数据包</h2><p className="muted">{desktop?'选择本机 ZIP 数据包，先查看目录及题目数量的变化，再确认导入。':'上传数据包，先查看目录及题目数量的变化，再确认导入。'}</p>{!desktop&&<Field label="题目数据包"><input type="file" accept=".zip,application/zip" disabled={busy} onChange={e=>{setFile(e.target.files?.[0]||null);clearPreview();setError('');setResult(null);}}/></Field>}<Button className="primary" disabled={busy||(!desktop&&!file)} onClick={upload}>{busy?<LoaderCircle size={16} className="spin"/>:<FileUp size={16}/>} {desktop?'选择数据包并预览':'上传并预览'}</Button></section>
 <section className="panel package-upload"><h2>资料导出</h2><p className="muted">将全部题目、目录、题图和关联原稿导出为 ZIP 数据包，可通过资料导入使用。</p><Button className="primary" disabled={exporting||busy||!desktop} onClick={exportLibrary}>{exporting?<LoaderCircle size={16} className="spin"/>:<Download size={16}/>} {exporting?'正在导出全部题库…':'导出全部题库'}</Button>{!desktop&&<p className="muted">请通过开发版启动入口打开程序后导出。</p>}</section>
 {busy&&!preview&&importProgress&&<div role="status" className="panel compact"><p>{importProgress.stage} · {importProgress.progress}%</p><progress style={{width:'100%'}} aria-label="数据包预览进度" value={importProgress.progress} max={100}/></div>}
 {error&&<div className="error-panel package-error" role="alert">{error}</div>}
 {result&&<div className="panel package-result" role="status">导入完成：新增 {result.new} 题，更新 {result.updated} 题，保留本地编辑 {result.kept_local} 题。</div>}
 {preview&&<section className="package-preview">
  <div className="package-summary panel"><div><h2>{preview.package.title}</h2><p>版本 {preview.package.revision} · 新增 {preview.counts.new} · 更新 {preview.counts.updated} · 无变化 {preview.counts.unchanged} · 本地有编辑 {preview.counts.conflicts}</p></div><div className="detail-buttons"><Button disabled={busy} onClick={clearPreview}>放弃本次预览</Button><Button className="primary" disabled={busy} onClick={apply}>{busy?<LoaderCircle size={16} className="spin"/>:<Check size={16}/>} 确认导入</Button></div></div>
  {preview.structure?<ImportStructurePreview value={preview.structure}/>:<p className="help-text">当前服务尚未提供目录变化，请重启更新后的程序并重新上传。</p>}
  {preview.counts.conflicts>0&&<section className="panel package-conflict-review"><h3>本地编辑冲突（{preview.counts.conflicts} 题）</h3><div className="package-conflict-actions"><span className="package-conflict-hint">本地编辑默认保留；已选采用新版 {incoming.length} 题。</span><Button disabled={busy} onClick={()=>setIncoming(preview.changes.filter(change=>change.kind==='conflict').map(change=>change.key))}>全部采用新版</Button><Button disabled={busy||!incoming.length} onClick={()=>setIncoming([])}>全部保留本地</Button></div><div className="package-changes">{preview.changes.filter(change=>change.kind==='conflict').map(change=><PackageChangeRow key={change.key} change={change} previewId={preview.preview_id} busy={busy} adopt={incoming.includes(change.key)} onAdopt={adopt=>setIncoming(current=>adopt?[...current,change.key]:current.filter(key=>key!==change.key))}/>)}</div></section>}
  <PackageQuestionDetails changes={preview.changes.filter(change=>change.kind==='new'||change.kind==='updated')} previewId={preview.preview_id} busy={busy}/>
 </section>}
 </>;
}
function PackageChangeRow({change,busy,previewId,adopt=false,onAdopt}:{previewId?:string;change:PackagePreview['changes'][number];busy:boolean;adopt?:boolean;onAdopt?:(value:boolean)=>void}){
 const names={new:'新增',updated:'更新',unchanged:'无变化',conflict:'本地有编辑'};
 return <article className="panel package-change"><div className="package-change-heading"><span className={cx('tag',change.kind==='conflict'&&'amber-tag')}>{names[change.kind]}</span><h3>题目 {change.id??change.key}</h3>{change.kind==='conflict'&&<select aria-label={`${change.id??change.key}冲突处理`} value={adopt?'incoming':'local'} disabled={busy} onChange={e=>onAdopt?.(e.target.value==='incoming')}><option value="local">保留本地版本</option><option value="incoming">采用新版</option></select>}</div>{change.path&&<p className="package-change-path">{change.path.join(' › ')}</p>}{(change.local||change.incoming)&&<PackageComparison change={change} previewId={previewId}/>}</article>;
}
function PackageQuestionDetails({changes,busy,previewId}:{previewId?:string;changes:PackagePreview['changes'];busy:boolean}){
 const [expanded,setExpanded]=useState(false);
 if(!changes.length)return null;
 return <details className="panel package-question-details" onToggle={e=>setExpanded(e.currentTarget.open)}><summary>查看题目明细（{changes.length} 题）</summary>{expanded&&<div className="package-changes">{changes.map(change=><PackageChangeRow key={change.key} change={change} previewId={previewId} busy={busy}/>)}</div>}</details>;
}

type ContentFields={knowledge:string[];methods:string[];difficulty:number;answer_html:string;latex:string;notes:string};
type ContentQuestion={id:number;expected_revision:number;stem_html:string;changed_fields:(keyof ContentFields)[];before:ContentFields;after:ContentFields;answer_changed:boolean};
type ContentPreview={preview_id:string;expires_in:number;count:number;questions:ContentQuestion[]};
const contentLabels:Record<keyof ContentFields,string>={knowledge:'知识点',methods:'方法',difficulty:'难度',answer_html:'答案',latex:'LaTeX',notes:'备注'};
function ContentWorkspace({selected,toast,onDone}:{selected:number[];toast:(m:string,e?:boolean)=>void;onDone:()=>void}){
 const [file,setFile]=useState<File|null>(null);const [preview,setPreview]=useState<ContentPreview|null>(null);const [reviewed,setReviewed]=useState<number[]>([]);const [answers,setAnswers]=useState<number[]>([]);const [busy,setBusy]=useState(false);const [error,setError]=useState('');const [expires,setExpires]=useState(0);const [now,setNow]=useState(Date.now());
 const desktop=isDesktop();const activeToken=useRef<string|null>(null);const requestRun=useRef(0);
 const cancelPreview=useCallback((token:string|null)=>{if(desktop&&token)void api('/content/cancel',json('POST',{preview_id:token})).catch(()=>{});},[desktop]);
 const clearPreview=()=>{cancelPreview(activeToken.current);activeToken.current=null;setPreview(null);setReviewed([]);setAnswers([]);};
 useEffect(()=>()=>{requestRun.current+=1;cancelPreview(activeToken.current);activeToken.current=null;},[cancelPreview]);
 useEffect(()=>{const timer=setInterval(()=>setNow(Date.now()),1000);return()=>clearInterval(timer);},[]);
 const upload=async()=>{if(!desktop&&!file)return;const request=++requestRun.current;setBusy(true);setError('');clearPreview();try{let next:ContentPreview|null;if(desktop){next=await contentPreviewOpen<ContentPreview>();}else{const form=new FormData();form.append('file',file!);next=await api<ContentPreview>('/content/preview',{method:'POST',body:form});}if(request!==requestRun.current){cancelPreview(next?.preview_id||null);return;}if(!next)return;activeToken.current=next.preview_id;setPreview(next);setExpires(Date.now()+next.expires_in*1000);setNow(Date.now());toast('校验通过，题库尚未修改，请逐题核对');}catch(e){if(request===requestRun.current)setError((e as Error).message);}finally{if(request===requestRun.current)setBusy(false);}};
 const apply=async()=>{if(!preview)return;const request=++requestRun.current;setBusy(true);setError('');try{const result=await api<{updated:number}>('/content/apply',json('POST',{preview_id:preview.preview_id,reviewed_ids:reviewed,answer_reviewed_ids:answers}));onDone();if(request!==requestRun.current)return;activeToken.current=null;setPreview(null);setFile(null);setReviewed([]);setAnswers([]);toast(`已人工确认并保存 ${result.updated} 道题目`);}catch(e){if(request===requestRun.current)setError((e as Error).message);}finally{if(request===requestRun.current)setBusy(false);}};
 const toggle=(id:number,checked:boolean,answer=false)=>{const setter=answer?setAnswers:setReviewed;setter(ids=>checked?[...ids,id]:ids.filter(v=>v!==id));};
 const value=(v:ContentFields[keyof ContentFields])=>Array.isArray(v)?v.join('、')||'（空）':String(v)||'（空）';const expired=!!preview&&now>=expires;
 return <><div className="page-heading"><div><div className="eyebrow">LOCAL CONTENT FILES</div><h1>把题目内容，填写完整<span className="heading-dot">.</span></h1><p>导出已有题的 JSON，交给外部 AI 按项目说明填写，再手动上传、逐题核对并保存。</p></div></div>
 <div className="content-file-layout"><section className="panel compact"><h2>1. 导出待填写模板</h2><p className="muted">本次入选 {selected.length} 道题。可导出本次入选题目，或在题目详情导出单题。</p><div className="detail-buttons"><Button disabled={busy||!selected.length} onClick={()=>downloadTemplate(selected,toast)}><Download size={16}/> 导出入选题 JSON</Button><Button disabled={busy} onClick={()=>downloadTemplate(undefined,toast)}><Download size={16}/> 导出全部题 JSON</Button></div><p className="help-text">{desktop?'将导出的 JSON 交给外部 AI 按项目填写说明处理，再选择填写结果逐题核对。程序只处理你手动选择的文件。':'给外部 AI 的说明在项目根目录“项目AI填写说明.md”。将结果保存为 content/inbox/填写结果.json。程序只处理你手动上传的文件。'}</p></section>
 <section className="panel compact"><h2>2. {desktop?'选择':'上传'}填写结果</h2>{!desktop&&<Field label="填写后的 JSON 文件" hint="最大 16MB；只允许更新已有题目的填写字段。"><input disabled={busy} type="file" accept=".json,application/json" onChange={e=>{setFile(e.target.files?.[0]||null);clearPreview();setError('');}}/></Field>}<Button className="primary" disabled={busy||(!desktop&&!file)} onClick={upload}>{busy?<LoaderCircle size={16} className="spin"/>:<FileUp size={16}/>} {desktop?'选择填写结果并预览':'上传并预览'}</Button><p className="help-text">{desktop&&'最大 16MB；只允许更新已有题目的填写字段。'}预览不写入题库。题干、图片、原题 ID 与来源保持导出时的内容；有错误时整个文件拒绝导入。</p></section></div>
 {error&&<div className="error-panel content-error" role="alert">{error}</div>}
 {preview&&<><div className="list-heading"><h2>3. 逐题核对 <span>{preview.count}</span></h2><p>{expired?'预览已过期，请重新上传':`有效期剩余 ${Math.ceil((expires-now)/60000)} 分钟；服务重启后失效`}</p></div><div className="content-review-list">{preview.questions.map(q=><article key={q.id} className="panel compact content-review"><h3>题 {q.id}</h3><p className="muted">版本 {q.expected_revision} · {q.changed_fields.length?`改动：${q.changed_fields.map(k=>contentLabels[k]).join('、')}`:'填写字段没有变化'}</p><details><summary>对照原题、图片与续页</summary><Preview title={`题${q.id}原题对照`} html={q.stem_html} height={320}/></details><div className="content-comparison-scroll"><table className="content-comparison"><thead><tr><th>字段</th><th>当前内容</th><th>填写后内容</th></tr></thead><tbody>{(Object.keys(contentLabels) as (keyof ContentFields)[]).filter(k=>k!=='answer_html').map(k=><tr key={k} className={q.changed_fields.includes(k)?'changed':''}><th>{contentLabels[k]}{q.changed_fields.includes(k)&&<small>已改动</small>}</th><td><pre>{value(q.before[k])}</pre></td><td><pre>{value(q.after[k])}</pre></td></tr>)}</tbody></table></div><div className="content-answer-comparison"><div><h4>当前答案</h4><Preview title={`题${q.id}当前答案`} html={q.before.answer_html} height={200}/></div><div><h4>填写后答案 {q.answer_changed&&<span className="tag amber-tag">已改动</span>}</h4><Preview title={`题${q.id}填写后答案`} html={q.after.answer_html} height={200}/></div></div><details><summary>查看答案 HTML 原文</summary><div className="content-answer-comparison"><pre>{q.before.answer_html||'（空）'}</pre><pre>{q.after.answer_html||'（空）'}</pre></div></details><div className="content-confirmations"><label className="check-label"><input disabled={busy||expired} type="checkbox" checked={reviewed.includes(q.id)} onChange={e=>toggle(q.id,e.target.checked)}/> 已逐题核对题 {q.id} 的填写内容，确认保存</label><label className="check-label"><input disabled={busy||expired||!q.after.answer_html.trim()} type="checkbox" checked={answers.includes(q.id)} onChange={e=>toggle(q.id,e.target.checked,true)}/> 题 {q.id} 的答案已另行人工核验，可用于教师版导出</label></div><p className="help-text">{q.answer_changed?'答案发生变化：未勾选答案核验时，保存后该答案为待核验。':'答案未变化时，保留原有答案核验状态；此处可另行确认。'}空答案不可核验。</p></article>)}</div><div className="content-save panel compact"><p>已确认 {reviewed.length} / {preview.count} 道题；答案另行核验 {answers.length} 道。所有题目确认后，整个批次一起保存。</p><Button className="primary" disabled={busy||expired||reviewed.length!==preview.count} onClick={apply}>{busy?<LoaderCircle size={17} className="spin"/>:<Save size={17}/>} 确认并保存填写内容</Button><Button disabled={busy} onClick={clearPreview}>放弃本次预览</Button></div></>}
 </>;
}

type BackupRestorePreview={preview_id:string;filename:string;counts:{questions:number;baskets:number;snapshots:number;mistakes:number;assets:number;originals:number};warnings?:{code:string;message?:string;count?:number}[]};
function restoreWarningText(warning:NonNullable<BackupRestorePreview['warnings']>[number]){
 const labels:Record<string,string>={basket_references_deleted_questions:'部分题篮引用的题目已删除',snapshot_references_deleted_basket:'部分快照的原题篮已删除',snapshot_freezes_deleted_questions:'部分快照保留了已删除题目的历史内容',unlinked_original_preserved:'备份含未关联目录的原稿，将按原样保留'};
 return (warning.message||labels[warning.code]||'备份含需注意的历史记录')+(warning.count?`（${warning.count} 项）`:'');
}
function SettingsView({toast,onDone}:{toast:(m:string,e?:boolean)=>void;onDone:()=>void}){
 const [busy,setBusy]=useState(false);const [restoreFile,setRestoreFile]=useState<File|null>(null);const [confirmRestore,setConfirmRestore]=useState(false);const [restorePreview,setRestorePreview]=useState<BackupRestorePreview|null>(null);const [error,setError]=useState('');
 const desktop=isDesktop();const activeToken=useRef<string|null>(null);const requestRun=useRef(0);
 const cancelPreview=useCallback((token:string|null)=>{if(desktop&&token)void api('/restore/cancel',json('POST',{preview_id:token})).catch(()=>{});},[desktop]);
 useEffect(()=>()=>{requestRun.current+=1;cancelPreview(activeToken.current);activeToken.current=null;},[cancelPreview]);
 const closeRestore=()=>{if(busy)return;cancelPreview(activeToken.current);activeToken.current=null;setRestorePreview(null);setConfirmRestore(false);setError('');};
 const backup=async()=>{const request=++requestRun.current;setBusy(true);setError('');try{if(desktop){const saved=await backupCreate();if(request===requestRun.current&&saved)toast('备份已保存');}else{const result=await api<{download_url:string}>('/backup',json('POST',{}));if(request!==requestRun.current)return;const a=document.createElement('a');a.href=result.download_url;a.download='';a.click();toast('备份已生成，正在下载');}}catch(e){if(request===requestRun.current)setError((e as Error).message);}finally{if(request===requestRun.current)setBusy(false);}};
 const previewRestore=async()=>{const request=++requestRun.current;setBusy(true);setError('');cancelPreview(activeToken.current);activeToken.current=null;setRestorePreview(null);try{const next=await backupRestorePreviewOpen<BackupRestorePreview>();if(request!==requestRun.current){cancelPreview(next?.preview_id||null);return;}if(!next)return;activeToken.current=next.preview_id;setRestorePreview(next);setConfirmRestore(true);}catch(e){if(request===requestRun.current)setError((e as Error).message);}finally{if(request===requestRun.current)setBusy(false);}};
 const chooseRestore=()=>{void coordinateUnsaved(previewRestore,()=>true,'恢复前请先处理所有未保存修改。');};
 const applyRestore=async()=>{if(desktop?!restorePreview:!restoreFile)return;const request=++requestRun.current;setBusy(true);setError('');try{if(desktop){await api('/restore/apply',json('POST',{preview_id:restorePreview!.preview_id}));}else{const form=new FormData();form.append('file',restoreFile!);await api('/restore',{method:'POST',body:form});}onDone();if(request!==requestRun.current)return;activeToken.current=null;setRestorePreview(null);setConfirmRestore(false);setRestoreFile(null);toast('备份恢复完成');}catch(e){if(request===requestRun.current)setError((e as Error).message);}finally{if(request===requestRun.current)setBusy(false);}};
 const restore=()=>{void coordinateUnsaved(applyRestore,()=>true,'恢复会替换整个工作区，请先处理所有未保存修改。');};
 return <><div className="page-heading"><div><div className="eyebrow">WORKSPACE SETTINGS</div><h1>一个可靠的教学工作空间<span className="heading-dot">.</span></h1><p>定期备份积累的题目、组卷与教学记录。</p></div></div>
 <div className="settings-layout"><section className="panel compact"><div className="section-icon amber"><ShieldCheck size={22}/></div><h2>备份工作空间</h2><p className="muted">将题库、图片、题篮和错题记录保存为备份文件，便于迁移与恢复。</p><Button className="primary" onClick={backup} disabled={busy}><Download size={17}/> {desktop?'创建并保存备份':'创建并下载备份'}</Button><p className="help-text">备份包含题库、素材、题篮与错题记录，兼容保留旧版历史数据；不包含历史导出文件。</p></section>
 <section className="panel compact"><h2>从备份恢复</h2><p className="muted">选择斐常有数生成的备份包，恢复已有教学资料。</p>{!desktop&&<Field label="备份文件"><input type="file" accept=".zip" disabled={busy} onChange={e=>setRestoreFile(e.target.files?.[0]||null)}/></Field>}<Button onClick={desktop?chooseRestore:()=>{setError('');setConfirmRestore(true);}} disabled={busy||(!desktop&&!restoreFile)}><FolderOpen size={16}/> {desktop?'选择备份并预览':'恢复备份'}</Button></section></div>
 {error&&!confirmRestore&&<div className="error-panel" role="alert">{error}</div>}
 {confirmRestore&&<Modal title="恢复工作空间备份" onClose={closeRestore}><div className="stack"><p>将从 <b>{desktop?restorePreview?.filename:restoreFile?.name}</b> 恢复工作空间。恢复可能替换本机已有题库与记录，建议先创建当前备份。</p>
 {desktop&&restorePreview&&<><p>题目 {restorePreview.counts.questions} · 题篮 {restorePreview.counts.baskets}{restorePreview.counts.snapshots>0?` · 历史归档 ${restorePreview.counts.snapshots}`:''} · 错题记录 {restorePreview.counts.mistakes} · 题图 {restorePreview.counts.assets} · 原稿 {restorePreview.counts.originals}</p>{restorePreview.warnings?.map((warning,index)=><div className="error-panel" role="alert" key={warning.code+index}>{restoreWarningText(warning)}</div>)}</>}
 {error&&<div className="error-panel" role="alert">{error}</div>}<Button onClick={backup} disabled={busy}><Download size={16}/> {desktop?'先保存当前备份':'先下载当前备份'}</Button></div><div className="modal-actions"><Button disabled={busy} onClick={closeRestore}>取消</Button><Button className="primary" disabled={busy} onClick={restore}>{busy?<LoaderCircle size={16} className="spin"/>:<RefreshCw size={16}/>} 确认恢复</Button></div></Modal>}</>;
}

