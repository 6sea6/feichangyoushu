from pathlib import Path
import sqlite3,json,re,shutil,hashlib
ROOT=Path(__file__).resolve().parents[2];QA=Path(__file__).resolve().parent
c=sqlite3.connect((ROOT/'dev-runtime/test-data/workspace/bank.sqlite3').as_uri()+'?mode=ro',uri=True)
records=dict(c.execute('select id,payload from questions'))
questions=[json.loads(records[i])|{'id':i} for i in range(1398,1404)]
c.close()
(QA/'live-before.json').write_text(json.dumps({str(i):hashlib.sha256(raw.encode()).hexdigest() for i,raw in records.items()}),'utf-8')
cases=[{'name':'before','title':'短题图旁空白对照','questions':questions[3:5]},
       {'name':'after','title':'短题图旁空白对照','questions':questions[3:5],'fit_pages':True},
       {'name':'context','title':'连续填空题排版验收','questions':questions,'fit_pages':True}]
(QA/'cases.json').write_text(json.dumps(cases,ensure_ascii=False,indent=2),'utf-8')
(QA/'assets').mkdir(exist_ok=True)
assets={}
for q in questions:
 for name in re.findall(r'/assets/([^"<>]+)',q.get('stem_html','')):
  source=ROOT/'dev-runtime/test-data/workspace/assets'/name
  shutil.copyfile(source,QA/'assets'/name);assets[str(source)]=hashlib.sha256(source.read_bytes()).hexdigest()
(QA/'assets-before.json').write_text(json.dumps(assets,indent=2),'utf-8')
shutil.copyfile(ROOT/'qa/table-border-20261030/render-word.ps1',QA/'render-word.ps1')
print('Independent snapshots: 6 real fill questions, 1 approved diagram; no live data writes.')
