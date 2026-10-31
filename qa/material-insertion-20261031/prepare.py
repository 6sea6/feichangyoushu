from pathlib import Path
from lxml import etree as E
import sqlite3,json,re,copy,shutil,hashlib

QA=Path(__file__).resolve().parent;ROOT=QA.parents[1];LIVE=ROOT/'dev-runtime/test-data/workspace'
if not (QA/'baseline.sqlite3').exists():
 c=sqlite3.connect((LIVE/'bank.sqlite3').as_uri()+'?mode=ro',uri=True);d=sqlite3.connect(QA/'baseline.sqlite3');c.backup(d);d.close();c.close()
c=sqlite3.connect((QA/'baseline.sqlite3').as_uri()+'?mode=ro',uri=True)
rows=list(c.execute('select id,payload from questions'));matches=[(i,json.loads(raw)) for i,raw in rows if json.loads(raw).get('source_key')=='course:g7-tests-20261030:test2-q22'];assert len(matches)==1
id,q=matches[0];pages=copy.deepcopy(q['pages']);first=pages[0];figure=q['course_layout'][0]['figures'][0];src=figure['src'];fid=figure['id']
groups=list(re.finditer(r'<div\b[^>]*class="figure-group"[^>]*>\s*<img\b[^>]*>\s*</div>',first['html']));assert len(groups)==1
group=groups[0][0];assert src in group
protected=group.replace('class="figure-group"',f'class="figure-group anchored-figure" data-figure-id="{fid}"',1)
html=first['html'][:groups[0].start()]+first['html'][groups[0].end():]
paras=list(re.finditer(r'<p\b[^>]*>.*?</p>',html,re.S))
plain=lambda raw:''.join(E.HTML(raw).itertext())
a=[p for p in paras if plain(p[0]).strip().startswith('a.')];b=[p for p in paras if plain(p[0]).strip().startswith('b.')];assert len(a)==len(b)==1 and a[0].end()<=b[0].start()
first['html']=html[:a[0].end()]+protected+html[a[0].end():]
assert plain(first['html'])==plain(q['pages'][0]['html'])
patch={'patches':[{'id':id,'source_key':q['source_key'],'expected_revision':q.get('revision',1),'before_pages':q['pages'],'changes':{'pages':pages}}]}
(QA/'patch.json').write_text(json.dumps(patch,ensure_ascii=False,indent=2),'utf-8')
other=[]
for i,raw in rows:
 x=json.loads(raw);layout=x.get('course_layout') or [];figs=[f for p in layout for f in p.get('figures',[])];body=''.join(p.get('html','') for p in x.get('pages',[]))
 if i!=id and len(layout)>1 and len(figs)>1 and len({f.get('src') for f in figs})<len(figs) and 'anchored-figure' not in body and 'figure-anchor' not in body:
  other.append({'id':i,'source_key':x.get('source_key'),'number':x.get('number'),'status':'read-only candidate; insertion needs original-source review, no automatic move'})
(QA/'other-read-only.json').write_text(json.dumps(other,ensure_ascii=False,indent=2),'utf-8')
protected_files={p:hashlib.sha256(Path(p).read_bytes()).hexdigest() for p in json.loads((ROOT/'qa/source-print-20261031/protected.json').read_text('utf-8'))}
(QA/'protected.json').write_text(json.dumps(protected_files,ensure_ascii=False,indent=2),'utf-8')
for folder in ['workspace','conflict-workspace']:
 w=QA/folder;w.mkdir();shutil.copy2(QA/'baseline.sqlite3',w/'bank.sqlite3');(w/'assets').mkdir();shutil.copy2(LIVE/src.lstrip('/'),w/src.lstrip('/'))
bad=copy.deepcopy(patch);bad['patches'][0]['expected_revision']+=1;(QA/'conflict-patch.json').write_text(json.dumps(bad,ensure_ascii=False),'utf-8')
w=QA/'workspace';conn=sqlite3.connect(w/'bank.sqlite3');bid=conn.execute('select coalesce(max(id),0)+1 from baskets').fetchone()[0];basket={'id':bid,'name':'独立材料插入点验收','question_ids':[id],'items':[{'question_id':id,'score':None,'answer_space':0}],'settings':{'space_mode':'manual','answer_space':0}};conn.execute('insert into baskets(id,payload) values(?,?)',(bid,json.dumps(basket,ensure_ascii=False)));conn.commit();conn.close()
cases=[]
for entry,source in [('catalog',{'kind':'catalog','question_ids':[id]}),('basket',{'kind':'basket','basket_id':bid,'draft':None})]:
 for fmt in ['pdf','docx']:
  cases.append({'name':entry+'-'+fmt,'workspace':str(w),'request':{'source':source,'format':fmt,'teacher':False,'title':'双统计图正文插入点验收','settings':{'space_mode':'manual','answer_space':0}}})
(QA/'requests.json').write_text(json.dumps(cases,ensure_ascii=False,indent=2),'utf-8')
print(json.dumps({'target':id,'revision':q.get('revision'),'other_read_only_candidates':len(other),'protected_files':len(protected_files),'normal_exports':len(cases)},ensure_ascii=False))
