from pathlib import Path
import sqlite3,json,re,shutil,hashlib
Q=Path(__file__).resolve().parent;R=Q.parents[1];LIVE=R/'dev-runtime/test-data/workspace'
def write(n,v):(Q/n).write_text(json.dumps(v,ensure_ascii=False,indent=2),'utf-8')
with sqlite3.connect(LIVE.joinpath('bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True)as s:
 with sqlite3.connect(Q/'baseline.sqlite3')as b:s.backup(b)
 records=[dict(json.loads(p),id=i)for i,p in s.execute('select id,payload from questions')]
paper=[q for q in records if q.get('lesson')=='初一年级数学学科期末模拟集中练习'];paper.sort(key=lambda q:int(q['source_key'].rsplit('q',1)[1]));assert len(paper)==25
write('paper-before.json',paper);w=Q/'workspace';w.mkdir();shutil.copy2(Q/'baseline.sqlite3',w/'bank.sqlite3')
assets=set(re.findall(r'/assets/([a-zA-Z0-9_.-]+)',json.dumps(paper)))
for base in [Q/'assets',w/'assets']:
 base.mkdir()
 for n in assets:shutil.copy2(LIVE/'assets'/n,base/n)
original=Path('D:/实验/wen/目前/初一年级数学学科期末模拟集中练习.docx');shutil.copy2(original,Q/'before.docx')
shutil.copy2(Q.parent/'q14-q16-spacing-20261102/before.pdf',Q/'before-wps.pdf')
write('protected.json',{str(p):hashlib.sha256(p.read_bytes()).hexdigest()for p in list((LIVE/'assets').glob('*'))+[original]if p.is_file()})
req={'source':{'kind':'catalog','question_ids':[q['id']for q in paper]},'format':'docx','teacher':False,'title':'初一年级数学学科期末模拟集中练习'}
write('cases.json',[{'name':'paper','workspace':str(w),'request':req,'fit_pages':True}])
reqs=[]
for kind in ['catalog','basket']:
 for fmt in ['docx','pdf']:
  r=json.loads(json.dumps(req));r['format']=fmt;c={'name':kind+'-'+fmt,'workspace':str(w),'request':r}
  if kind=='basket':r['source']={'kind':'basket','basket_id':0};c['basket_question_ids']=[paper[i-1]['id']for i in [2,3,5,13,14,15,16]];r['title']='选择填空-借位图带收尾复核'
  reqs.append(c)
write('requests.json',reqs);print('Prepared',len(paper),'questions',len(assets),'assets')
