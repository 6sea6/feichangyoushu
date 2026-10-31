from pathlib import Path
import sqlite3,json,re,hashlib,shutil

QA=Path(__file__).resolve().parent;ROOT=QA.parents[1];LIVE=ROOT/'dev-runtime/test-data/workspace'
with sqlite3.connect((LIVE/'bank.sqlite3').as_uri()+'?mode=ro',uri=True) as src,sqlite3.connect(QA/'baseline.sqlite3') as dst:src.backup(dst)
with sqlite3.connect(QA/'baseline.sqlite3') as c:
    rows=[dict(json.loads(raw),id=i)for i,raw in c.execute("select id,payload from questions where source_key like 'course:g7-tests-20261030:test3-q%'")]
rows.sort(key=lambda q:int(q['number']));assert len(rows)==25
assets=set(re.findall(r'/assets/[0-9a-f]{64}\.[a-zA-Z0-9]+',json.dumps(rows,ensure_ascii=False)))
workspace=QA/'workspace';workspace.mkdir();(workspace/'assets').mkdir();shutil.copy2(QA/'baseline.sqlite3',workspace/'bank.sqlite3')
for a in assets:shutil.copy2(LIVE/a.lstrip('/'),workspace/a.lstrip('/'))
selected=[q['id']for q in rows if q['number']in ['16','17','18','19','25']]
with sqlite3.connect(workspace/'bank.sqlite3') as c:
    bid=c.execute('select coalesce(max(id),0)+1 from baskets').fetchone()[0]
    basket={'id':bid,'name':'公共分页规则验收','question_ids':selected,'items':[{'question_id':i,'score':None,'answer_space':3}for i in selected],'settings':{'space_mode':'auto','answer_space':3}}
    c.execute('insert into baskets(id,payload)values(?,?)',(bid,json.dumps(basket,ensure_ascii=False)))
requests=[]
for name,title,source in [('catalog','初一年级数学学科集中作业',{'kind':'catalog','question_ids':[q['id']for q in rows]}),('basket',basket['name'],{'kind':'basket','basket_id':bid,'draft':None})]:
    for fmt in ['pdf','docx']:requests.append({'name':name+'-'+fmt,'workspace':str(workspace),'request':{'source':source,'format':fmt,'teacher':False,'title':title}})
(QA/'requests.json').write_text(json.dumps(requests,ensure_ascii=False,indent=2),'utf-8')
protected={p:hashlib.sha256(Path(p).read_bytes()).hexdigest()for p in json.loads((ROOT/'qa/grid-size-20-15-20261031/protected.json').read_text('utf-8'))}
for p in Path('D:/实验/wen/目前').iterdir():
    if p.is_file():protected[str(p)]=hashlib.sha256(p.read_bytes()).hexdigest()
(QA/'protected.json').write_text(json.dumps(protected,ensure_ascii=False,indent=2),'utf-8')
for source,target in [('初一年级数学学科集中作业.docx','before.docx'),('初一年级数学学科集中作业1.pdf','before-word.pdf'),('初一年级数学学科集中作业.pdf','before-native.pdf')]:shutil.copy2(Path('D:/实验/wen/目前')/source,QA/target)
(QA/'selection.json').write_text(json.dumps({'catalog':[q['id']for q in rows],'basket':selected},ensure_ascii=False,indent=2),'utf-8')
print(json.dumps({'questions':len(rows),'assets':len(assets),'exports':len(requests),'protected_files':len(protected)}))
