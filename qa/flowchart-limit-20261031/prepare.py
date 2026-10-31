from pathlib import Path
from PIL import Image
import sqlite3,json,hashlib,copy,shutil,re,xml.etree.ElementTree as ET
QA=Path(__file__).resolve().parent;ROOT=QA.parents[1];LIVE=ROOT/'dev-runtime/test-data/workspace'
if not (QA/'baseline.sqlite3').exists():
 c=sqlite3.connect((LIVE/'bank.sqlite3').as_uri()+'?mode=ro',uri=True);d=sqlite3.connect(QA/'baseline.sqlite3');c.backup(d);d.close();c.close()
c=sqlite3.connect((QA/'baseline.sqlite3').as_uri()+'?mode=ro',uri=True)
patches=[];assets=set();existing=[]
for id,raw in c.execute('select id,payload from questions'):
 q=json.loads(raw);plan=q.get('print_layout') or {}
 if q.get('source_key') in ['course:g7-tests-20261030:test7-q15','course:g7-tests-20261030:test1-q22']:
  changed=copy.deepcopy(plan);assert len(changed['figures'])==1;assert changed['figures'][0]['role']=='diagram';assert 'width_mm' not in changed['figures'][0];changed['figures'][0]['role']='flowchart'
  patches.append({'id':id,'source_key':q['source_key'],'expected_revision':q.get('revision',1),'changes':{'print_layout':changed}})
  assets.update(f['src'] for p in q['course_layout'] for f in p.get('figures',[]))
 for f in plan.get('figures',[]):
  if f.get('role')=='flowchart':
   decl=next(x for p in q.get('course_layout',[]) for x in p.get('figures',[]) if x['id']==f['id']);path=LIVE/decl['src'].lstrip('/')
   if path.suffix.lower()=='.svg':
    node=ET.fromstring(path.read_bytes());box=node.get('viewBox','').split();w,h=map(float,box[2:]) if len(box)==4 else (float(re.match(r'[\d.]+',node.get('width',''))[0]),float(re.match(r'[\d.]+',node.get('height',''))[0]))
   else:
    with Image.open(path) as im:w,h=im.size
   ref=[30,34,38][{'simple':0,'standard':1,'complex':2}.get(f.get('complexity'),1)] if q.get('question_type') in ['选择题','填空题'] else [36,40,44][{'simple':0,'standard':1,'complex':2}.get(f.get('complexity'),1)]
   old=min(ref/min(w,h),175/w,100/h);new=min(old,ref*2/max(w,h)) if f.get('width_mm') is None else old
   existing.append({'id':id,'source_key':q.get('source_key'),'pixels':[w,h],'manual_width_mm':f.get('width_mm'),'old_auto_mm':[round(w*old,2),round(h*old,2)],'new_auto_mm':[round(w*new,2),round(h*new,2)],'database_action':'read-only'})
assert {p['id'] for p in patches}=={1334,1477}
(QA/'patch.json').write_text(json.dumps({'patches':patches},ensure_ascii=False,indent=2),'utf-8');(QA/'existing-flowcharts.json').write_text(json.dumps(existing,ensure_ascii=False,indent=2),'utf-8')
protected={p:hashlib.sha256(Path(p).read_bytes()).hexdigest() for p in json.loads((ROOT/'qa/material-insertion-20261031/protected.json').read_text('utf-8'))};(QA/'protected.json').write_text(json.dumps(protected,ensure_ascii=False,indent=2),'utf-8')
for folder in ['workspace','conflict-workspace']:
 w=QA/folder;w.mkdir();shutil.copy2(QA/'baseline.sqlite3',w/'bank.sqlite3');(w/'assets').mkdir()
 for asset in assets:shutil.copy2(LIVE/asset.lstrip('/'),w/asset.lstrip('/'))
bad=copy.deepcopy(patches);bad[-1]['expected_revision']+=1;(QA/'conflict-patch.json').write_text(json.dumps({'patches':bad},ensure_ascii=False),'utf-8')
w=QA/'workspace';db=sqlite3.connect(w/'bank.sqlite3');bid=db.execute('select coalesce(max(id),0)+1 from baskets').fetchone()[0];ids=[1477,1334];basket={'id':bid,'name':'流程图双倍上限独立验收','question_ids':ids,'items':[{'question_id':i,'score':None,'answer_space':0} for i in ids],'settings':{'space_mode':'manual','answer_space':0}};db.execute('insert into baskets(id,payload) values(?,?)',(bid,json.dumps(basket,ensure_ascii=False)));db.commit();db.close()
cases=[]
for name,source in [('week10',{'kind':'catalog','question_ids':[1477]}),('week14',{'kind':'catalog','question_ids':[1334]}),('basket',{'kind':'basket','basket_id':bid,'draft':None})]:
 for fmt in ['pdf','docx']:cases.append({'name':name+'-'+fmt,'workspace':str(w),'request':{'source':source,'format':fmt,'teacher':False,'title':'流程图双倍最长边验收','settings':{'space_mode':'manual','answer_space':0}}})
(QA/'requests.json').write_text(json.dumps(cases,ensure_ascii=False,indent=2),'utf-8');print(json.dumps({'updated_targets':[p['id'] for p in patches],'existing_flowcharts_read_only':len(existing),'protected_files':len(protected),'normal_exports':len(cases)}))
