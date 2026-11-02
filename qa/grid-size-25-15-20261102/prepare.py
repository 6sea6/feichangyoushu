from pathlib import Path
import sqlite3,json,re,shutil,hashlib
Q=Path(__file__).resolve().parent;R=Q.parents[1];LIVE=R/'dev-runtime/test-data/workspace'
def write(name,v):(Q/name).write_text(json.dumps(v,ensure_ascii=False,indent=2),'utf-8')
with sqlite3.connect(LIVE.joinpath('bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True)as s:
 with sqlite3.connect(Q/'baseline.sqlite3')as b:s.backup(b)
 records=[dict(json.loads(p),id=i)for i,p in s.execute('select id,payload from questions')]
paper=[q for q in records if q.get('lesson')=='初一年级数学学科期末模拟集中练习'and q.get('source_key','').startswith('course:g7-tests-20261030:')]
assert len(paper)==25,len(paper)
paper.sort(key=lambda q:int(q['source_key'].rsplit('q',1)[1]));write('paper-before.json',paper)
workspace=Q/'workspace';workspace.mkdir();shutil.copy2(Q/'baseline.sqlite3',workspace/'bank.sqlite3')
assets=set(re.findall(r'/assets/([a-zA-Z0-9_.-]+)',json.dumps(paper)))
for base in [Q/'assets',workspace/'assets']:
 base.mkdir()
 for name in assets:shutil.copy2(LIVE/'assets'/name,base/name)
original=Path(r'D:/实验/wen/目前/初一年级数学学科期末模拟集中练习.docx');shutil.copy2(original,Q/'before.docx')
write('protected.json',{str(p):hashlib.sha256(p.read_bytes()).hexdigest()for p in list((LIVE/'assets').glob('*'))+[original]if p.is_file()})
req={'source':{'kind':'catalog','question_ids':[q['id']for q in paper]},'format':'docx','teacher':False,'title':'期末模拟-图组联合选型'}
write('cases.json',[{'name':'paper','workspace':str(workspace),'request':req,'fit_pages':True}])
requests=[]
for kind in ['catalog','basket']:
 for fmt in ['docx','pdf']:
  request=json.loads(json.dumps(req));request['format']=fmt
  case={'name':kind+'-'+fmt,'workspace':str(workspace),'request':request}
  if kind=='basket':request['source']={'kind':'basket','basket_id':0};case['basket_question_ids']=[paper[i-1]['id']for i in [8,9]];request['title']='图组联合选型-题篮复核'
  requests.append(case)
write('requests.json',requests)
print('Prepared',len(paper),'questions',len(assets),'assets')
