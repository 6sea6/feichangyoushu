from pathlib import Path
import sqlite3,json,re,shutil,hashlib
Q=Path(__file__).resolve().parent;ROOT=Q.parents[1];LIVE=ROOT/'dev-runtime/test-data/workspace'
with sqlite3.connect((LIVE/'bank.sqlite3').as_uri()+'?mode=ro',uri=True)as c,sqlite3.connect(Q/'baseline.sqlite3')as out:c.backup(out)
W=Q/'workspace';W.mkdir();(W/'assets').mkdir();shutil.copy2(Q/'baseline.sqlite3',W/'bank.sqlite3')
with sqlite3.connect(Q/'baseline.sqlite3')as c:
 rows=[dict(json.loads(p),id=i)for i,p in c.execute("select id,payload from questions where source_key like 'course:g7-tests-20261030:test1-q%'")]
rows.sort(key=lambda q:int(q['number']));assert rows
feedback=next(q for q in rows if q['number']=='8')
assets=set(re.findall(r'/assets/[0-9a-f]{64}\.[a-zA-Z0-9]+',json.dumps(rows,ensure_ascii=False)))
for a in assets:shutil.copy2(LIVE/a.lstrip('/'),W/a.lstrip('/'))
F=Q/'fixture-workspace';F.mkdir();shutil.copy2(Q/'baseline.sqlite3',F/'bank.sqlite3');ids=[]
sources=['请选择正确结论','甲'*42,'甲'*44,'甲'*46+'，'+'乙'*43,'甲'*45+'，。'+'乙'*42]
with sqlite3.connect(F/'bank.sqlite3')as c:
 for n,body in enumerate(sources):
  q=feedback.copy()
  for key in ['id','source_pages','course_layout','print_layout']:q.pop(key,None)
  html='<p>'+body+'<span class="answer-parentheses">(　　)</span></p>'+''.join(f'<p class="option"><span class="option-label">{a}.</span>{i}</p>'for i,a in enumerate('ABCD',1))
  q.update(source_key=f'qa:wrap-realign:{n}',number=str(n+1),revision=1,body_edited=True,pages=[{'id':'p','html':html}],stem_html=html,plain_text=body,answer_html='',answer_reviewed=False)
  ids.append(c.execute('insert into questions(source_key,payload)values(?,?)',(q['source_key'],json.dumps(q,ensure_ascii=False))).lastrowid)
with sqlite3.connect(W/'bank.sqlite3')as c:
 bid=c.execute('select coalesce(max(id),0)+1 from baskets').fetchone()[0]
 basket={'id':bid,'name':'换行括号复核','question_ids':[feedback['id']],'items':[{'question_id':feedback['id'],'score':None,'answer_space':3}],'settings':{'answer_placeholder':False}}
 c.execute('insert into baskets(id,payload)values(?,?)',(bid,json.dumps(basket,ensure_ascii=False)))
requests=[]
for name,title,root,source in [('catalog','第14周-换行括号复核',W,{'kind':'catalog','question_ids':[q['id']for q in rows]}),('basket','隧道题-换行复核',W,{'kind':'basket','basket_id':bid}),('boundary','单行与标点换行边界',F,{'kind':'catalog','question_ids':ids})]:
 for fmt in ['pdf','docx']:requests.append({'name':name+'-'+fmt,'workspace':str(root),'request':{'source':source,'format':fmt,'teacher':False,'title':title,'settings':{'answer_placeholder':False,'space_mode':'auto','answer_space':3}}})
(Q/'requests.json').write_text(json.dumps(requests,ensure_ascii=False,indent=2),'utf-8')
(Q/'feedback.json').write_text(json.dumps(feedback,ensure_ascii=False,indent=2),'utf-8')
protected={str(p):hashlib.sha256(p.read_bytes()).hexdigest()for p in (LIVE/'assets').rglob('*')if p.is_file()}
for directory in [Path('D:/实验/wen/目前'),Path('D:/实验/wen/样例')]:
 for p in directory.iterdir():
  if p.is_file()and not p.name.startswith('~$'):protected[str(p)]=hashlib.sha256(p.read_bytes()).hexdigest()
(Q/'protected.json').write_text(json.dumps(protected,ensure_ascii=False,indent=2),'utf-8')
shutil.copy2(Path('D:/实验/wen/目前/第14周周末作业.docx'),Q/'before.docx')
cases=[{'name':'feedback','title':'隧道题断行测量','workspace':str(W),'request':{'source':{'kind':'catalog','question_ids':[feedback['id']]},'format':'docx','teacher':False},'fit_pages':True}]
(Q/'cases.json').write_text(json.dumps(cases,ensure_ascii=False,indent=2),'utf-8')
print({'real_questions':len(rows),'fixtures':len(ids),'assets':len(assets),'protected':len(protected)})
