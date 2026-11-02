from pathlib import Path
import sqlite3,json,re,shutil,hashlib
Q=Path('qa/choice-figures-table-20261101').resolve();ROOT=Path.cwd();LIVE=ROOT/'dev-runtime/test-data/workspace'
with sqlite3.connect((LIVE/'bank.sqlite3').as_uri()+'?mode=ro',uri=True)as c,sqlite3.connect(Q/'baseline.sqlite3')as dest:c.backup(dest)
W=Q/'workspace';W.mkdir();(W/'assets').mkdir();shutil.copy2(Q/'baseline.sqlite3',W/'bank.sqlite3')
with sqlite3.connect(Q/'baseline.sqlite3')as c:
 rows=[dict(json.loads(p),id=i)for i,p in c.execute("select id,payload from questions where source_key like 'course:g7-tests-20261030:test1-q%'")]
rows.sort(key=lambda x:int(x['number']));assets=set(re.findall(r'/assets/[0-9a-f]{64}\.\w+',json.dumps(rows,ensure_ascii=False)))
(Q/'assets').mkdir()
for a in assets:
 shutil.copy2(LIVE/a.lstrip('/'),W/a.lstrip('/'));shutil.copy2(LIVE/a.lstrip('/'),Q/a.lstrip('/'))
source=next(q for q in rows if q['number']=='4');variants=[]
with sqlite3.connect(W/'bank.sqlite3')as c:
 for path in ['ordinary','authored','edited']:
  q=json.loads(json.dumps(source,ensure_ascii=False).replace('test1-q4',f'qa-option-{path}'));q.pop('id',None)
  q.update(source_key=f'qa:option-group:{path}',number='88',body_edited=path=='edited')
  if path=='authored':
   for p in q['course_layout']:p['layout']='authored'
  ident=c.execute('insert into questions(source_key,payload)values(?,?)',(q['source_key'],json.dumps(q,ensure_ascii=False))).lastrowid;variants.append(ident)
 table=next(q for q in rows if q['number']=='21');q=json.loads(json.dumps(table,ensure_ascii=False));q.pop('id',None);q.update(source_key='qa:table-figure:manual',number='999')
 for figure in q['print_layout']['figures']:figure['width_mm']=30
 manual_id=c.execute('insert into questions(source_key,payload)values(?,?)',(q['source_key'],json.dumps(q,ensure_ascii=False))).lastrowid
 bid=c.execute('select coalesce(max(id),0)+1 from baskets').fetchone()[0]
 basket={'id':bid,'name':'圈号与图表布局复核','question_ids':[1314,1316,1333],'items':[{'question_id':n,'score':None,'answer_space':3}for n in [1314,1316,1333]],'settings':{'answer_placeholder':False}}
 c.execute('insert into baskets(id,payload)values(?,?)',(bid,json.dumps(basket,ensure_ascii=False)))
requests=[]
for name,title,source_spec in [('catalog','第14周-圈号与图表修正',{'kind':'catalog','question_ids':[q['id']for q in rows]}),('basket','圈号与图表-重点复核',{'kind':'basket','basket_id':bid})]:
 for fmt in ['docx','pdf']:requests.append({'name':name+'-'+fmt,'workspace':str(W),'request':{'source':source_spec,'format':fmt,'title':title,'teacher':False}})
requests.append({'name':'boundaries-pdf','workspace':str(W),'request':{'source':{'kind':'catalog','question_ids':variants+[manual_id]},'format':'pdf','title':'图形缩放与人工尺寸边界','teacher':False}})
(Q/'requests.json').write_text(json.dumps(requests,ensure_ascii=False,indent=2),'utf-8')
(Q/'cases.json').write_text(json.dumps([{'name':'paper','workspace':str(W),'request':requests[0]['request'],'fit_pages':True}, {'name':'boundaries','workspace':str(W),'request':requests[-1]['request'],'fit_pages':True}],ensure_ascii=False,indent=2),'utf-8')
(Q/'fixtures.json').write_text(json.dumps({'variant_ids':variants,'manual_table_id':manual_id,'real_ids':[q['id']for q in rows],'asset_count':len(assets)},indent=2),'utf-8')
shutil.copy2(Path('D:/实验/wen/目前/第14周周末作业.docx'),Q/'before.docx')
protected={str(p):hashlib.sha256(p.read_bytes()).hexdigest()for p in (LIVE/'assets').rglob('*')if p.is_file()}
for directory in [Path('D:/实验/wen/目前'),Path('D:/实验/wen/样例')]:
 for p in directory.iterdir():
  if p.is_file()and not p.name.startswith('~$'):protected[str(p)]=hashlib.sha256(p.read_bytes()).hexdigest()
(Q/'protected.json').write_text(json.dumps(protected,ensure_ascii=False,indent=2),'utf-8')
print({'real_questions':len(rows),'assets':len(assets),'fixtures':variants+[manual_id],'protected':len(protected)})
