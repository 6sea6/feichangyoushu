from pathlib import Path
import sqlite3,json,re,hashlib,shutil
QA=Path(__file__).resolve().parent;ROOT=QA.parents[1];LIVE=ROOT/'dev-runtime/test-data/workspace'
assert not (QA/'baseline.sqlite3').exists()
with sqlite3.connect((LIVE/'bank.sqlite3').as_uri()+'?mode=ro',uri=True) as src,sqlite3.connect(QA/'baseline.sqlite3') as dst:src.backup(dst)
workspace=QA/'workspace';workspace.mkdir();(workspace/'assets').mkdir();shutil.copy2(QA/'baseline.sqlite3',workspace/'bank.sqlite3')
with sqlite3.connect(QA/'baseline.sqlite3') as c:
    all_questions=[dict(json.loads(raw),id=i)for i,raw in c.execute('select id,payload from questions')]
rows=sorted([q for q in all_questions if q['source_key'].startswith('course:g7-tests-20261030:test3-q')],key=lambda q:int(q['number']))
assert len(rows)==25
assets=set(re.findall(r'/assets/[0-9a-f]{64}\.[a-zA-Z0-9]+',json.dumps(all_questions,ensure_ascii=False)))
for a in assets:
    source=LIVE/a.lstrip('/')
    if source.exists():shutil.copy2(source,workspace/a.lstrip('/'))
selected=[q['id']for q in rows if q['number']in ['1','12','16','19']]
with sqlite3.connect(workspace/'bank.sqlite3') as c:
    bid=c.execute('select coalesce(max(id),0)+1 from baskets').fetchone()[0]
    basket={'id':bid,'name':'答题占位公共规则验收','question_ids':selected,'items':[{'question_id':i,'score':None,'answer_space':3}for i in selected],'settings':{'space_mode':'auto','answer_space':3}}
    c.execute('insert into baskets(id,payload)values(?,?)',(bid,json.dumps(basket,ensure_ascii=False)))
requests=[]
for name,title,source in [('catalog','集中作业-答题占位',{'kind':'catalog','question_ids':[q['id']for q in rows]}),('basket',basket['name'],{'kind':'basket','basket_id':bid,'draft':None})]:
    for on in [False,True]:
        for fmt in ['pdf','docx']:requests.append({'name':name+('-on-'if on else'-off-')+fmt,'workspace':str(workspace),'request':{'source':source,'format':fmt,'teacher':False,'title':title+('-开启'if on else'-关闭'),'settings':{'space_mode':'auto','answer_space':3,'answer_placeholder':on}}})
requests.append({'name':'classroom-html','workspace':str(workspace),'request':{'source':{'kind':'basket','basket_id':bid},'format':'html','teacher':False,'settings':{'answer_placeholder':True}}})
(QA/'requests.json').write_text(json.dumps(requests,ensure_ascii=False,indent=2),'utf-8')
previous=json.loads((ROOT/'qa/word-pagination-20261031/protected.json').read_text('utf-8'))
protected={p:hashlib.sha256(Path(p).read_bytes()).hexdigest()for p in previous if Path(p).is_file()}
(QA/'previously_protected_missing_at_start.json').write_text(json.dumps([p for p in previous if not Path(p).is_file()],ensure_ascii=False,indent=2),'utf-8')
(QA/'protected.json').write_text(json.dumps(protected,ensure_ascii=False,indent=2),'utf-8')
(QA/'selection.json').write_text(json.dumps({'catalog':[q['id']for q in rows],'basket':selected},ensure_ascii=False,indent=2),'utf-8')
print(json.dumps({'questions':len(all_questions),'copied_assets':len(list((workspace/'assets').iterdir())),'exports':len(requests),'protected_files':len(protected)}))
